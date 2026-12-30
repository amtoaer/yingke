//! App catalogue, playback, comments and device-aware transport.
//! SPDX-License-Identifier: GPL-3.0-only
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use flate2::{Compression, write::GzEncoder};
use reqwest::{Client, Method, StatusCode, header};
use serde_json::{Value, json};
use tokio::sync::Mutex;

use super::DeviceStore;
use super::device::Device;
use crate::service::{CommentPage, DramaSource, Feed, People};
use crate::sign::{
    DeviceIdentity, DeviceProfile, Process, SearchCursor, SignedRequest, UA_PLAYBACK,
    aes_cbc_decrypt_no_padding, b64_decode, build_danmaku_query, hex_decode, now_ms, random_bytes,
    sha512, sign_comment_headers, sign_playback_v5, signed_metadata, signed_search, tab_request,
};
use crate::{Chart, Codec, Error, Page, Query, Result, Stream};
use yingke_core::{Comment, Episode, Media, Person, Show};

const TAB_APIS: [&str; 3] = [
    "https://api5-normal-sinfonlineb.fqnovel.com/reading/bookapi/video_tab/multi_video_model/v1/",
    "https://api5-normal-hl.fqnovel.com/reading/bookapi/video_tab/multi_video_model/v1/",
    "https://api5-normal-lf.fqnovel.com/reading/bookapi/video_tab/multi_video_model/v1/",
];
const VIDEO_DETAIL_API: &str =
    "https://api5-normal-sinfonlineb.fqnovel.com/novel/player/video_detail/v1/";
const PLAYBACK_V5_API: &str =
    "https://api5-normal-sinfonlinea.fqnovel.com/novel/player/multi_video_model/player/v1";
const COMMENT_BASE: &str = "https://api5-normal-sinfonlineb.fqnovel.com";
const UA_COMMENT: &str = "com.phoenix.read/73532 (Linux; U; Android 16; zh_CN; 25053RT47C; Build/BP2A.250605.031.A3; Cronet/TTNetVersion:04657795 2026-01-23 QuicVersion:c67e9834 2025-09-08)";
const APP_DETAIL_UA: &str = "okhttp/4.12.0";
const UA_PLAYBACK_V5: &str = "com.phoenix.read/74332 (Linux; U; Android 16; zh_CN; 25053RT47C; Build/BP2A.250605.031.A3; Cronet/TTNetVersion:8d40f833 2026-03-03 QuicVersion:21ac1950 2025-11-18)";
const KDF_SALT: &str = "4dd4c2e6b83162090e52b3c7a6733ba41cb2462b829ab58a196b39db57177524f49baf7f08e8d68d26a72e37c1a95a2f1f05a51892aef2949732b62a38aadd58";

#[derive(Clone, Default)]
struct CatalogCursor {
    offset: u64,
    session_id: String,
}

pub struct AppSource {
    inner: Arc<Inner>,
}

struct Inner {
    devices: DeviceStore,
    process: Process,
    client: Client,
    rotation: Mutex<u64>,
    catalogs: Mutex<HashMap<(String, String, u32), CatalogCursor>>,
    searches: Mutex<HashMap<(String, u32), SearchCursor>>,
    stars: Mutex<HashMap<(String, u32), CatalogCursor>>,
}

impl Clone for AppSource {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl AppSource {
    pub fn new(data_dir: std::path::PathBuf) -> Result<Self> {
        let client = Client::builder()
            .user_agent("Yingke/0.3 (Linux; app)")
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(12))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(crate::net)?;
        let process = Process::new();
        let devices = DeviceStore::new(data_dir, client.clone(), process.clone());
        Ok(Self {
            inner: Arc::new(Inner {
                devices,
                process,
                client,
                rotation: Mutex::new(0),
                catalogs: Mutex::new(HashMap::new()),
                searches: Mutex::new(HashMap::new()),
                stars: Mutex::new(HashMap::new()),
            }),
        })
    }

    async fn device(&self) -> Result<Device> {
        self.inner.devices.get().await
    }

    async fn rotate_device(&self, previous: &str) -> Result<Device> {
        const MIN_INTERVAL_MS: u64 = 30_000;
        let mut last = self.inner.rotation.lock().await;
        let current = self.device().await?;
        if current.device_id != previous {
            return Ok(current);
        }
        let now = now_ms();
        if now.saturating_sub(*last) < MIN_INTERVAL_MS {
            return Err(Error::Busy);
        }
        let device = self.inner.devices.rotate(previous).await?;
        *last = now_ms();
        Ok(device)
    }

    async fn profile(
        &self,
        version_code: &str,
        version_name: &str,
    ) -> Result<(Device, DeviceProfile)> {
        let device = self.device().await?;
        let profile = DeviceStore::profile(&device, version_code, version_name);
        Ok((device, profile))
    }

    async fn send(&self, request: SignedRequest, method: Method, max: usize) -> Result<Value> {
        let _device = self.device().await?;
        let cookie = self.inner.devices.cookie_header(&request.url).await;
        let mut builder = self.inner.client.request(method, &request.url);
        for (key, value) in &request.headers {
            if key.eq_ignore_ascii_case("cookie") {
                continue;
            }
            builder = builder.header(key, value);
        }
        if !cookie.is_empty() {
            builder = builder.header(header::COOKIE, cookie);
        }
        if let Some(body) = request.body {
            builder = builder.body(body);
        }
        let response = builder.send().await.map_err(crate::net)?;
        let status = response.status();
        self.inner.devices.update_cookies(&response).await;
        if status != StatusCode::OK {
            return Err(match status.as_u16() {
                401 | 403 => Error::Authorization,
                404 => Error::Unavailable,
                410 => Error::Expired,
                429 => Error::Busy,
                code => Error::Status(code),
            });
        }
        let bytes = read_body(response, max).await?;
        if bytes.iter().all(u8::is_ascii_whitespace) {
            return Err(Error::Empty);
        }
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Shape)?;
        if !value.is_object() {
            return Err(Error::Shape);
        }
        let code = value
            .get("code")
            .or_else(|| value.get("Code"))
            .or_else(|| value.get("status_code"))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        if code != 0 {
            return Err(if code == 110001 {
                Error::Busy
            } else {
                Error::App(format!("App 接口返回业务错误（{code}）"))
            });
        }
        Ok(value)
    }

    async fn page_search(&self, keyword: &str, page: u32) -> Result<Page> {
        if keyword.is_empty() || keyword.chars().count() > 80 || !(1..=50).contains(&page) {
            return Err(Error::Url);
        }
        let (_, profile) = self.profile("73932", "7.3.9.32").await?;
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
            let mut candidates = Vec::new();
            if let Some(video) = find_video(cell) {
                candidates.push((cell, video, false));
            }
            let nested = cell["lynx_data"]
                .as_str()
                .and_then(|s| serde_json::from_str::<Value>(s).ok());
            let subcells = nested
                .as_ref()
                .and_then(|v| v["cell_data"].as_array())
                .or_else(|| cell["cell_data"].as_array());
            for subcell in subcells.into_iter().flatten() {
                if let Some(video) = find_video(subcell) {
                    candidates.push((subcell, video, true));
                }
            }
            for (cell, video, nested) in candidates {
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
                let matched = matches_keyword(keyword, &video, &title, &cell);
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
        let mut cursors = self.inner.searches.lock().await;
        if has_more {
            let cursor = SearchCursor {
                search_id: text(&tab["search_id"]),
                passback: text(&tab["passback"]),
                next_offset: tab["next_offset"].as_u64(),
            };
            cursors.insert((keyword.to_string(), page + 1), cursor);
        }
        drop(cursors);
        Ok(Page {
            items,
            source: Feed::Catalogue,
            more: has_more && page < 50,
            ..Default::default()
        })
    }

    async fn page_catalog(&self, category: &str, genre: &str, page: u32) -> Result<Page> {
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
        let (_, profile) = self.profile("73532", "7.3.5.32").await?;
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

    async fn page_rank(&self, category: &str, page: u32) -> Result<Page> {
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
            ("tab_type", if page == 1 { "26" } else { "18" }.to_string()),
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
        let (_, profile) = self.profile("73532", "7.3.5.32").await?;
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
        let rows: Vec<&Value> = cell_data
            .iter()
            .flat_map(|cell| match &cell["video_data"] {
                Value::Array(items) => items.iter().collect::<Vec<_>>(),
                Value::Object(_) => vec![&cell["video_data"]],
                _ => Vec::new(),
            })
            .collect();
        let content_types: &[i64] = match category {
            "hot-drama" => &[1, 1004],
            "hot-real-drama" => &[1],
            _ => &[1004],
        };
        let items = cards(
            &rows.into_iter().cloned().collect::<Vec<_>>(),
            content_types,
        );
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

    async fn page_stars(&self, people: People, page: u32) -> Result<Page> {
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
        let (_, profile) = self.profile("73532", "7.3.5.32").await?;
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
            let gender = infer_gender(&name, &intro);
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

    async fn page_actor(&self, id: &str, page: u32) -> Result<Page> {
        if !crate::valid_id(id) || !(1..=100).contains(&page) {
            return Err(Error::Url);
        }
        let (_, profile) = self.profile("73532", "7.3.5.32").await?;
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

    async fn detail(&self, id: &str) -> Result<Page> {
        if !crate::valid_id(id) {
            return Err(Error::Url);
        }
        let (device, _) = self.profile("74532", "7.4.5.32").await?;
        let identity = DeviceIdentity {
            device_id: device.device_id.clone(),
            iid: device.iid.clone(),
            cdid: device.cdid.clone(),
        };
        let payload = serde_json::to_vec(&json!({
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
        }))
        .map_err(|_| Error::Shape)?;
        let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
        std::io::Write::write_all(&mut gzip, &payload).map_err(|_| Error::Shape)?;
        let compressed = gzip.finish().map_err(|_| Error::Shape)?;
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
            ("iid", identity.iid),
            ("cdid", identity.cdid),
            ("device_id", identity.device_id),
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

    async fn play_model(&self, vid: &str) -> Result<Value> {
        let device = self.device().await?;
        if let Some(model) = self.play_model_v5(vid, device).await? {
            return Ok(model);
        }
        let device = self.device().await?;
        let identity = DeviceIdentity {
            device_id: device.device_id.clone(),
            iid: device.iid.clone(),
            cdid: device.cdid.clone(),
        };
        for base in TAB_APIS {
            let signed = tab_request(vid, &identity, base, &self.inner.process);
            match self.send(signed, Method::GET, 4 * 1024 * 1024).await {
                Ok(response) => {
                    let rows = if response["data"]["video_model_data"].is_object() {
                        &response["data"]["video_model_data"]
                    } else {
                        &response["data"]
                    };
                    let raw = &rows[vid]["video_model"];
                    let model = if let Some(text) = raw.as_str() {
                        serde_json::from_str::<Value>(text).map_err(|_| Error::Shape)?
                    } else {
                        raw.clone()
                    };
                    if model["video_list"].is_object() || model["video_list"].is_array() {
                        return Ok(model);
                    }
                }
                Err(Error::Busy | Error::Authorization) => return Err(Error::Busy),
                Err(_) => continue,
            }
        }
        Err(Error::Unavailable)
    }

    async fn play_model_v5(&self, vid: &str, mut device: Device) -> Result<Option<Value>> {
        let payload = serde_json::to_vec(&json!({
            "biz_param": {
                "detail_page_version": 0,
                "device_level": 1,
                "disable_digg_stat": false,
                "disable_video_relate_book": false,
                "need_all_video_definition": true,
                "need_mp4_align": false,
                "use_os_player": false,
                "use_server_dns": false,
                "video_platform": 1024
            },
            "mixed_video_id_map": {"1004": [vid]},
            "dr_scene": "player"
        }))
        .map_err(|_| Error::Shape)?;
        let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
        std::io::Write::write_all(&mut gzip, &payload).map_err(|_| Error::Shape)?;
        let body = gzip.finish().map_err(|_| Error::Shape)?;
        let mut rotated = false;
        let mut retried = false;
        loop {
            let values = vec![
                ("device_platform", "android".to_string()),
                ("os", "android".to_string()),
                ("ssmix", "a".to_string()),
                ("_rticket", String::new()),
                ("cdid", device.cdid.clone()),
                ("channel", "update_64".to_string()),
                ("aid", "8662".to_string()),
                ("app_name", "novelread".to_string()),
                ("version_code", "74332".to_string()),
                ("version_name", "7.4.3.32".to_string()),
                ("manifest_version_code", "74332".to_string()),
                ("update_version_code", "74332".to_string()),
                ("resolution", "1280*2772".to_string()),
                ("dpi", "520".to_string()),
                ("device_type", "25053RT47C".to_string()),
                ("device_brand", "Redmi".to_string()),
                ("language", "zh".to_string()),
                ("os_api", "36".to_string()),
                ("os_version", "16".to_string()),
                ("ac", "wifi".to_string()),
                ("host_abi", "arm64-v8a".to_string()),
                ("dragon_device_type", "phone".to_string()),
                ("pv_player", "74332".to_string()),
                ("compliance_status", "0".to_string()),
                ("need_personal_recommend", "1".to_string()),
                ("player_so_load", "1".to_string()),
                ("is_android_pad_screen", "0".to_string()),
                ("iid", device.iid.clone()),
                ("device_id", device.device_id.clone()),
            ];
            let now = now_ms();
            let Some(signed) = sign_playback_v5(
                PLAYBACK_V5_API,
                &values,
                Some(&body),
                now,
                &self.inner.process,
            ) else {
                return Ok(None);
            };
            let random = u32::from_le_bytes(random_bytes::<4>()) & 0x7fff_ffff;
            let mut headers = signed.headers;
            headers.push(("User-Agent".into(), UA_PLAYBACK_V5.into()));
            headers.push((
                "Accept".into(),
                "application/json; charset=utf-8,application/x-protobuf".into(),
            ));
            headers.push(("x-xs-from-web".into(), "0".into()));
            headers.push(("Content-Encoding".into(), "gzip".into()));
            headers.push(("x-ss-dp".into(), "8662".into()));
            headers.push(("lc".into(), "101".into()));
            headers.push(("x-reading-request".into(), format!("{now}-{random}")));
            let request = SignedRequest {
                url: signed.url,
                headers,
                body: Some(body.clone()),
            };
            let response = match self.send(request, Method::POST, 8 * 1024 * 1024).await {
                Ok(response) => response,
                Err(Error::Empty) => {
                    if !retried {
                        retried = true;
                        let fresh = now_ms().saturating_sub(device.created_at) < 15_000;
                        tokio::time::sleep(Duration::from_millis(if fresh { 1_500 } else { 300 }))
                            .await;
                        continue;
                    }
                    if !rotated {
                        match self.rotate_device(&device.device_id).await {
                            Ok(next) => {
                                device = next;
                                rotated = true;
                                retried = false;
                                continue;
                            }
                            Err(error) => return Err(error),
                        }
                    }
                    return Err(Error::Empty);
                }
                Err(Error::Busy | Error::Authorization) => return Err(Error::Busy),
                Err(Error::App(_) | Error::Unavailable | Error::Shape) => return Ok(None),
                Err(error) => return Err(error),
            };
            let data = &response["data"];
            let group = if data["1004"].is_object() {
                &data["1004"]
            } else {
                data
            };
            let entry = if group.get("video_model").is_some() {
                group
            } else {
                &group[vid]
            };
            let raw = &entry["video_model"];
            let model = if let Some(text) = raw.as_str() {
                serde_json::from_str::<Value>(text).map_err(|_| Error::Shape)?
            } else if raw.is_object() {
                raw.clone()
            } else {
                return Ok(None);
            };
            if model["video_list"].is_array()
                || model["video_list"].is_object()
                || model["dynamic_video"].is_object()
            {
                return Ok(Some(model));
            }
            return Ok(None);
        }
    }

    async fn resolve_stream(&self, vid: &str, quality: u32) -> Result<Stream> {
        let model = self.play_model(vid).await?;
        self.select_stream(&model, quality, async || {
            crate::bvc2::transcoder().await.is_some()
        })
        .await
    }

    async fn select_stream(
        &self,
        model: &Value,
        quality: u32,
        has_transcoder: impl AsyncFn() -> bool,
    ) -> Result<Stream> {
        let mut candidates = Vec::new();
        if let Some(list) = model["video_list"].as_object() {
            candidates.extend(list.values().cloned());
        } else if let Some(list) = model["video_list"].as_array() {
            candidates.extend(list.iter().cloned());
        }
        let mut rows = Vec::new();
        for item in candidates {
            let codec_name = text(&item["codec_type"]).trim().to_ascii_lowercase();
            let codec_name = if codec_name.is_empty() {
                text(&item["video_meta"]["codec_type"])
                    .trim()
                    .to_ascii_lowercase()
            } else {
                codec_name
            };
            let (codec, rank) = match codec_name.as_str() {
                "h264" | "avc" | "avc1" => (Codec::H264, 0),
                "hevc" | "h265" | "hvc1" | "hev1" | "bytevc1" => (Codec::Hevc, 1),
                "bytevc2" | "bvc2" => (Codec::ByteVc2, 2),
                _ => continue,
            };
            let meta = &item["video_meta"];
            let width = number(&item["vwidth"])
                .or_else(|| number(&item["width"]))
                .or_else(|| number(&meta["vwidth"]))
                .or_else(|| number(&meta["width"]))
                .unwrap_or_default();
            let height = number(&item["vheight"])
                .or_else(|| number(&item["height"]))
                .or_else(|| number(&meta["vheight"]))
                .or_else(|| number(&meta["height"]))
                .unwrap_or_default();
            let quality_text = nonempty(text(&item["quality_desc"]))
                .or_else(|| nonempty(text(&item["definition"])))
                .or_else(|| nonempty(text(&meta["definition"])))
                .or_else(|| nonempty(text(&item["height"])))
                .or_else(|| nonempty(text(&item["vheight"])))
                .unwrap_or_default();
            let pixels = if width > 0 && height > 0 {
                width.min(height)
            } else {
                quality_text
                    .chars()
                    .filter(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse::<u32>()
                    .unwrap_or_default()
            };
            let encrypt = &item["encrypt_info"];
            let spade =
                nonempty(text(&item["spade_a"])).or_else(|| nonempty(text(&encrypt["spade_a"])));
            let encrypt_flag = &encrypt["encrypt"];
            let clear_flag = matches!(encrypt_flag, Value::Bool(false))
                || encrypt_flag.as_i64() == Some(0)
                || matches!(encrypt_flag.as_str(), Some("0" | "false"));
            let has_protection = !encrypt.is_null() && !clear_flag;
            let key = if let Some(spade) = &spade {
                Some(derive_content_key(spade)?)
            } else if has_protection {
                return Err(Error::Protected);
            } else {
                None
            };
            let mut urls = Vec::new();
            for key in ["main_url", "backup_url"] {
                if let Some(url) = item[key].as_str()
                    && !url.is_empty()
                {
                    urls.push(url.to_string());
                }
            }
            if let Some(list) = item["backup_url_list"].as_array() {
                urls.extend(list.iter().filter_map(|v| v.as_str()).map(str::to_string));
            }
            let seed = model["key_seed"]
                .as_str()
                .filter(|s| !s.is_empty())
                .and_then(|s| b64_decode(s));
            for raw in urls {
                let url = if let Some(seed) = &seed {
                    decrypt_spade_url(&raw, seed)?
                } else {
                    clean_url(&raw)
                };
                if !trusted_cdn(&url) {
                    continue;
                }
                rows.push((pixels, rank, codec, key, width, height, url));
            }
        }
        if rows.is_empty() {
            return Err(Error::Protected);
        }
        rows.sort_by(|a, b| {
            let pixels_order = b.0.cmp(&a.0);
            if pixels_order != std::cmp::Ordering::Equal {
                return pixels_order;
            }
            a.1.cmp(&b.1)
        });
        if quality != 0 {
            rows.sort_by_key(|row| (row.0 != quality, row.0.abs_diff(quality), row.1));
        }
        let seconds = model["video_duration"].as_f64().unwrap_or_default().max(0.);
        let mut last_error = None;
        let mut skipped_bytevc2 = None;
        for (pixels, _, codec, key, width, height, url) in rows {
            if codec == Codec::ByteVc2 && (skipped_bytevc2.is_some() || !has_transcoder().await) {
                skipped_bytevc2.get_or_insert(pixels);
                continue;
            }
            let mut key = key;
            let mut plan = None;
            if codec != Codec::ByteVc2 && key.is_some() {
                match crate::cenc::probe(&self.inner.client, &url, UA_PLAYBACK).await {
                    Ok(probed) => {
                        if probed.encrypted {
                            plan = Some(Arc::new(probed));
                        } else {
                            key = None;
                        }
                    }
                    Err(error) => {
                        last_error = Some(error);
                        continue;
                    }
                }
            }
            return Ok(Stream {
                url,
                width,
                height,
                seconds,
                expires_at: None,
                quality: pixels,
                bytevc2_downgrade_from: skipped_bytevc2
                    .filter(|&higher| pixels > 0 && higher > pixels),
                refreshed: false,
                key,
                codec,
                user_agent: UA_PLAYBACK.into(),
                plan,
                proxy: None,
            });
        }
        Err(last_error.unwrap_or_else(crate::bvc2::missing_transcoder))
    }

    async fn comments_impl(&self, series: &str, episode: &str) -> Result<CommentPage> {
        if !crate::valid_id(series) || !crate::valid_id(episode) {
            return Err(Error::Url);
        }
        let device = self.device().await?;
        let mut items = Vec::new();
        let mut seen = HashSet::new();
        let mut start = 0u64;
        let mut duration = 3_600_000u64;
        let mut cursor = String::new();
        let mut truncated = false;
        let mut partial = false;
        let mut pages = 0;
        loop {
            pages += 1;
            if pages > 8 {
                truncated = true;
                break;
            }
            let stamp_ms = now_ms();
            let stamp = stamp_ms / 1000;
            let nonce: [u8; 11] = random_bytes();
            let raw_query = build_danmaku_query(stamp_ms, &device.device_id, &device.iid);
            let url =
                format!("{COMMENT_BASE}/novel/commentapi/comment/list/{episode}/v1/?{raw_query}");
            let mut headers = vec![
                ("User-Agent".to_string(), UA_COMMENT.to_string()),
                ("Accept".to_string(), "application/json".to_string()),
                ("X-XS-From-Web".to_string(), "0".to_string()),
                ("Sdk-Version".to_string(), "2".to_string()),
                (
                    "Content-Type".to_string(),
                    "application/json; charset=utf-8".to_string(),
                ),
                ("Comment-Source".to_string(), "601".to_string()),
                ("Server-Channel".to_string(), "1000".to_string()),
            ];
            headers.extend(sign_comment_headers(&raw_query, stamp, &nonce));
            let body = serde_json::to_vec(&json!({
                "comment_source": 601,
                "server_channel": 1000,
                "group_id": episode,
                "group_type": 30,
                "comment_type": 20,
                "sort": 1,
                "count": 90,
                "cursor": cursor,
                "aid": 8662,
                "compliance_status": 0,
                "business_param": {
                    "book_id": series,
                    "start_offset_time": start,
                    "playlet_item_duration": duration,
                    "need_danmaku_guide_type": [1, 3, 4, 2]
                }
            }))
            .map_err(|_| Error::Shape)?;
            let request = SignedRequest {
                url,
                headers,
                body: Some(body),
            };
            let payload = match self.send(request, Method::POST, 8 * 1024 * 1024).await {
                Ok(v) => v,
                Err(e) => {
                    if items.is_empty() {
                        return Err(e);
                    }
                    partial = true;
                    break;
                }
            };
            let data = &payload["data"];
            let mut page_items = 0;
            let mut next_ms = data["extra"]["next_query_danmaku_list_time"]
                .as_u64()
                .or_else(|| {
                    data["extra"]["next_query_danmaku_list_time"]
                        .as_str()
                        .and_then(|s| s.parse().ok())
                });
            let mut has_more: Option<bool> = None;
            if let Some(info) = data["common_list_info"].as_object() {
                let flag = &info["has_more"];
                if let Some(v) = flag.as_bool() {
                    has_more = Some(v);
                } else if let Some(v) = flag.as_str() {
                    has_more = Some(matches!(
                        v.to_ascii_lowercase().as_str(),
                        "1" | "true" | "yes"
                    ));
                }
                if let Some(cursor_value) = info.get("cursor") {
                    let parsed_cursor = if let Some(s) = cursor_value.as_str() {
                        serde_json::from_str::<Value>(s).ok()
                    } else {
                        None
                    };
                    let cursor_obj = parsed_cursor.as_ref().unwrap_or(cursor_value);
                    for key in ["end_offset_time", "next_offset_time", "offset"] {
                        if let Some(value) = cursor_obj[key]
                            .as_u64()
                            .or_else(|| cursor_obj[key].as_str().and_then(|s| s.parse().ok()))
                        {
                            if next_ms.is_none_or(|current| value > current) {
                                next_ms = Some(value);
                            }
                            break;
                        }
                    }
                    if let Some(cursor_str) = info.get("cursor").and_then(Value::as_str) {
                        cursor = cursor_str.to_string();
                    }
                }
            }
            if has_more == Some(false) {
                next_ms = None;
            }
            for raw in data["data_list"].as_array().into_iter().flatten() {
                let comment = &raw["comment"];
                let common = &comment["common"];
                let group = text(&common["group_id"]);
                if !group.is_empty() && group != episode {
                    continue;
                }
                if text(&common["status"]) != "1" {
                    continue;
                }
                let content = &common["content"];
                let content_text = if content.is_object() {
                    text(&content["text"])
                } else {
                    text(&content)
                };
                let time_raw = comment["expand"]["offset_time"]
                    .as_u64()
                    .or_else(|| comment["offset_time"].as_u64());
                let Some(time_ms) = time_raw else { continue };
                let at = time_ms as f64 / 1000.;
                if !(0.0..=604_800.0).contains(&at) {
                    continue;
                }
                let text = clean_control(&content_text);
                if text.is_empty() || text.chars().count() > 100 {
                    continue;
                }
                let key = ((at * 1000.).round() as u64, text.clone());
                if !seen.insert(key) {
                    continue;
                }
                items.push(Comment { at, text });
                page_items += 1;
                if items.len() >= 4000 {
                    truncated = true;
                    break;
                }
            }
            if items.len() >= 4000 {
                truncated = true;
                break;
            }
            let Some(next) = next_ms else { break };
            if next == 0 || next <= start || next > 604_800_000 {
                truncated = true;
                break;
            }
            if page_items == 0 && pages >= 2 {
                truncated = true;
                break;
            }
            start = next;
            duration = std::cmp::min(86_400_000, std::cmp::max(duration, start + 3_600_000));
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
        items.sort_by(|a, b| a.at.total_cmp(&b.at));
        Ok(CommentPage {
            items,
            truncated,
            partial,
        })
    }
}

impl DramaSource for AppSource {
    async fn artwork(&self, src: &str) -> Result<Vec<u8>> {
        let url = reqwest::Url::parse(src).map_err(|_| Error::Url)?;
        let host = url.host_str().unwrap_or_default();
        let trusted = url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none()
            && ["byteimg.com", "fqnovelpic.com"]
                .iter()
                .any(|domain| host == *domain || host.ends_with(&format!(".{domain}")));
        if !trusted {
            return Err(Error::Unsupported);
        }
        let response = self
            .inner
            .client
            .get(url)
            .send()
            .await
            .map_err(crate::net)?;
        if !response.status().is_success() {
            return Err(Error::Status(response.status().as_u16()));
        }
        let bytes = read_body(response, 8_000_000).await?;
        crate::image_bytes(bytes)
    }

    async fn page(&self, query: &Query) -> Result<Page> {
        match query {
            Query::Home => {
                let mut page = self.page_rank("hot-drama", 1).await?;
                page.banners = page.items.iter().take(4).cloned().collect();
                page.more = false;
                Ok(page)
            }
            Query::Rank(Chart::Hot, page) => self.page_rank("hot-drama", *page).await,
            Query::Rank(Chart::Real, page) => self.page_rank("hot-real-drama", *page).await,
            Query::Rank(Chart::Comic, page) => self.page_rank("hot-comic-drama", *page).await,
            Query::Rank(Chart::Ai, page) => self.page_rank("hot-ai-drama", *page).await,
            Query::Rank(..) => Err(Error::Unsupported),
            Query::Category(category, genre, page) => {
                let slug = match category {
                    crate::Category::Real => "real-drama",
                    crate::Category::Comic => "comic-drama",
                    crate::Category::Ai => "ai-drama",
                };
                self.page_catalog(slug, genre, *page).await
            }
            Query::Detail(id) => self.detail(id).await,
            Query::Actor(id, page) => self.page_actor(id, *page).await,
            Query::Stars(people, page) => self.page_stars(*people, *page).await,
            Query::Search(term, page) => self.page_search(term.trim(), *page).await,
        }
    }

    async fn stream(&self, series: &str, ep: &Episode, quality: u32) -> Result<Stream> {
        if !crate::valid_id(series) || !crate::valid_id(&ep.id) {
            return Err(Error::Url);
        }
        if !matches!(ep.source, Media::Catalogue { .. }) {
            return Err(Error::Unsupported);
        }
        self.resolve_stream(&ep.id, quality).await
    }

    async fn comments(&self, series: &str, episode: &str) -> Result<CommentPage> {
        self.comments_impl(series, episode).await
    }
}

async fn read_body(response: reqwest::Response, max: usize) -> Result<Vec<u8>> {
    let mut response = response;
    if response.content_length().is_some_and(|n| n > max as u64) {
        return Err(Error::Limit);
    }
    let mut out = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(crate::net)? {
        if out.len() + chunk.len() > max {
            return Err(Error::Limit);
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

fn text(value: &Value) -> String {
    if let Some(text) = value.as_str() {
        text.trim().to_string()
    } else if let Some(n) = value.as_u64() {
        n.to_string()
    } else if let Some(n) = value.as_i64() {
        n.to_string()
    } else if let Some(n) = value.as_f64() {
        n.to_string()
    } else {
        String::new()
    }
}

fn nonempty(value: String) -> Option<String> {
    (!value.is_empty()).then_some(value)
}

fn pick_text(value: &Value) -> Option<String> {
    nonempty(text(value))
}

fn number(value: &Value) -> Option<u32> {
    value
        .as_u64()
        .map(|n| n as u32)
        .or_else(|| value.as_str().and_then(|s| s.parse().ok()))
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

fn clean_control(value: &str) -> String {
    value
        .chars()
        .map(|c| {
            let code = c as u32;
            if code < 0x20 || code == 0x7f || c == '\u{2028}' || c == '\u{2029}' {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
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

fn find_video(cell: &Value) -> Option<Value> {
    let list = cell["video_data"].as_array()?;
    list.iter()
        .find(|video| {
            let id = text(&video["series_id"]);
            !id.is_empty() && id.len() <= 30 && id.bytes().all(|b| b.is_ascii_digit())
        })
        .cloned()
}

fn matches_keyword(keyword: &str, video: &Value, title: &str, cell: &Value) -> bool {
    let needle = keyword.to_lowercase();
    let mut haystack = vec![
        title.to_lowercase(),
        text(&video["alias_name"]).to_lowercase(),
        text(&video["series_intro"]).to_lowercase(),
        text(&video["video_desc"]).to_lowercase(),
        text(&video["tags"]).to_lowercase(),
        text(&video["category_list"]).to_lowercase(),
        text(&video["celebrities"]).to_lowercase(),
        text(&cell["search_high_light"]).to_lowercase(),
        text(&cell["series_intro"]).to_lowercase(),
        video.to_string().to_lowercase(),
        cell.to_string().to_lowercase(),
    ];
    haystack.retain(|s| !s.is_empty());
    haystack.iter().any(|s| s.contains(&needle))
}

fn cards(rows: &[Value], content_types: &[i64]) -> Vec<Show> {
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

fn infer_gender(name: &str, intro: &str) -> &'static str {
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
    let _ = name;
    "all"
}

fn derive_content_key(value: &str) -> Result<[u8; 16]> {
    let value = value.trim().replace('-', "+").replace('_', "/");
    let raw = b64_decode(&value).ok_or(Error::Shape)?;
    if raw.len() < 3 {
        return Err(Error::Shape);
    }
    let mut v8 = raw.len() as i64 - (raw[0] ^ raw[1] ^ raw[2]) as i64 + 47;
    v8 = v8.min(raw.len() as i64 - 1);
    if v8 < 33 || v8 > raw.len() as i64 - 1 {
        return Err(Error::Shape);
    }
    let v8 = v8 as usize;
    let mut work = raw[1..1 + v8].to_vec();
    let mut a = 85u8;
    let mut b = 246u8;
    for i in 0..v8 {
        let old = work[i];
        let previous = if i & 1 == 1 { a } else { b };
        if i & 1 == 1 {
            a = old;
        } else {
            b = old;
        }
        let pop = i.count_ones() as u8;
        work[i] = 0u8.wrapping_sub(21 + pop).wrapping_add(previous ^ old);
    }
    let hex = std::str::from_utf8(&work[1..33]).map_err(|_| Error::Shape)?;
    if hex.len() != 32 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::Shape);
    }
    let bytes = hex_decode(hex).ok_or(Error::Shape)?;
    bytes.try_into().map_err(|_| Error::Shape)
}

fn decrypt_spade_url(value: &str, seed: &[u8]) -> Result<String> {
    let raw = b64_decode(value.trim()).ok_or(Error::Shape)?;
    if raw.len() < 5 || raw[0] != 0xa8 || raw[2] != 0x01 || raw[3] != 0x00 {
        return Err(Error::Shape);
    }
    let cipher_len = ((raw.len() - 4) / 16) * 16;
    if cipher_len == 0 {
        return Err(Error::Shape);
    }
    let constants = hex_decode(KDF_SALT).ok_or(Error::Shape)?;
    let h1 = sha512(seed);
    let mut h2_input = Vec::with_capacity(64 + constants.len());
    h2_input.extend_from_slice(&h1);
    h2_input.extend_from_slice(&constants);
    let h2 = sha512(&h2_input);
    let key: [u8; 16] = h2[..16].try_into().map_err(|_| Error::Shape)?;
    let iv: [u8; 16] = h2[16..32].try_into().map_err(|_| Error::Shape)?;
    let mut plaintext = aes_cbc_decrypt_no_padding(&key, &iv, &raw[4..4 + cipher_len]);
    if let Some(last) = plaintext.last().copied()
        && (1..=16).contains(&last)
        && last as usize <= plaintext.len()
    {
        plaintext.truncate(plaintext.len() - last as usize);
    }
    while plaintext.last() == Some(&0) {
        plaintext.pop();
    }
    String::from_utf8(plaintext).map_err(|_| Error::Shape)
}

fn clean_url(value: &str) -> String {
    value
        .trim()
        .replace("\\/", "/")
        .replace("\\u0026", "&")
        .replace("&amp;", "&")
}

fn trusted_cdn(value: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(value) else {
        return false;
    };
    let host = url.host_str().unwrap_or_default();
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none_or(|port| port == 443)
        && ["qznovelvod.com", "fqnovelvod.com", "douyinvod.com"]
            .iter()
            .any(|domain| host == *domain || host.ends_with(&format!(".{domain}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variant(codec: &str, pixels: u32) -> Value {
        json!({
            "codec_type": codec, "width": pixels, "height": 1920,
            "main_url": "https://test.fqnovelvod.com/clip.mp4"
        })
    }

    #[tokio::test]
    async fn bytevc2_downgrade_respects_quality_preference_and_transcoder() {
        let app = AppSource::new(Default::default()).unwrap();
        let model = json!({"video_list": [
            variant("h264", 540), variant("bytevc2", 1080), variant("hevc", 720)
        ]});
        for quality in [0, 1080] {
            let stream = app
                .select_stream(&model, quality, async || false)
                .await
                .unwrap();
            assert_eq!((stream.codec, stream.quality), (Codec::Hevc, 720));
            assert_eq!(stream.bytevc2_downgrade_from, Some(1080));
        }
        let stream = app
            .select_stream(&model, 540, async || false)
            .await
            .unwrap();
        assert_eq!((stream.codec, stream.quality), (Codec::H264, 540));
        assert_eq!(stream.bytevc2_downgrade_from, None);

        let stream = app.select_stream(&model, 0, async || true).await.unwrap();
        assert_eq!((stream.codec, stream.quality), (Codec::ByteVc2, 1080));
        assert_eq!(stream.bytevc2_downgrade_from, None);
    }

    #[tokio::test]
    async fn bytevc2_same_quality_is_not_a_downgrade() {
        let app = AppSource::new(Default::default()).unwrap();
        let model = json!({"video_list": [
            variant("bvc2", 1080), variant("hevc", 1080), variant("h264", 1080)
        ]});
        let stream = app.select_stream(&model, 0, async || false).await.unwrap();
        assert_eq!((stream.codec, stream.quality), (Codec::H264, 1080));
        assert_eq!(stream.bytevc2_downgrade_from, None);
    }

    #[tokio::test]
    async fn bytevc2_only_requires_a_transcoder() {
        let app = AppSource::new(Default::default()).unwrap();
        let model =
            json!({"video_list": {"high": variant("bytevc2", 1080), "low": variant("bvc2", 720)}});
        assert!(matches!(
            app.select_stream(&model, 0, async || false).await,
            Err(Error::App(message)) if message.contains("未找到 ByteVC2 转码器")
        ));
    }
}
