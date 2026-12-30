//! Timed App comments.
//! SPDX-License-Identifier: GPL-3.0-only
use reqwest::Method;
use serde_json::{Value, json};
use std::{collections::HashSet, time::Duration};
use yingke_core::Comment;

use super::{AppSource, text};
use crate::service::CommentPage;
use crate::sign::{SignedRequest, build_danmaku_query, now_ms, random_bytes, sign_comment_headers};
use crate::{Error, Result};

const COMMENT_BASE: &str = "https://api5-normal-sinfonlineb.fqnovel.com";
const UA_COMMENT: &str = "com.phoenix.read/73532 (Linux; U; Android 16; zh_CN; 25053RT47C; Build/BP2A.250605.031.A3; Cronet/TTNetVersion:04657795 2026-01-23 QuicVersion:c67e9834 2025-09-08)";

const MAX_COMMENTS: usize = 4000;
const MAX_OFFSET_MS: u64 = 604_800_000;

impl AppSource {
    pub(super) async fn comments_impl(&self, series: &str, episode: &str) -> Result<CommentPage> {
        if !crate::valid_id(series) || !crate::valid_id(episode) {
            return Err(Error::Url);
        }
        let device = self.device().await?;
        let mut comments = Comments::default();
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
                    if comments.items.is_empty() {
                        return Err(e);
                    }
                    partial = true;
                    break;
                }
            };
            let data = &payload["data"];
            let before = comments.items.len();
            comments.append(data, episode);
            if comments.items.len() >= MAX_COMMENTS {
                truncated = true;
                break;
            }
            let Some(next) = next_offset(data, &mut cursor) else {
                break;
            };
            if next <= start || next > MAX_OFFSET_MS {
                truncated = true;
                break;
            }
            if comments.items.len() == before && pages >= 2 {
                truncated = true;
                break;
            }
            start = next;
            duration = std::cmp::min(86_400_000, std::cmp::max(duration, start + 3_600_000));
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
        let mut items = comments.items;
        items.sort_by(|a, b| a.at.total_cmp(&b.at));
        Ok(CommentPage {
            items,
            truncated,
            partial,
        })
    }
}

fn next_offset(data: &Value, cursor: &mut String) -> Option<u64> {
    fn millis(value: &Value) -> Option<u64> {
        value.as_u64().or_else(|| value.as_str()?.parse().ok())
    }

    let info = &data["common_list_info"];
    let has_more = &info["has_more"];
    if has_more == false
        || has_more
            .as_str()
            .is_some_and(|v| !matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
    {
        return None;
    }

    let raw = &info["cursor"];
    let parsed = raw.as_str().and_then(|s| {
        s.clone_into(cursor);
        serde_json::from_str::<Value>(s).ok()
    });
    let position = parsed.as_ref().unwrap_or(raw);
    let offset = ["end_offset_time", "next_offset_time", "offset"]
        .iter()
        .find_map(|key| millis(&position[key]));
    offset.max(millis(&data["extra"]["next_query_danmaku_list_time"]))
}

#[derive(Default)]
struct Comments {
    items: Vec<Comment>,
    seen: HashSet<(u64, String)>,
}

impl Comments {
    fn append(&mut self, data: &Value, episode: &str) {
        for raw in data["data_list"].as_array().into_iter().flatten() {
            let comment = &raw["comment"];
            let common = &comment["common"];
            let group = text(&common["group_id"]);
            if (!group.is_empty() && group != episode) || text(&common["status"]) != "1" {
                continue;
            }
            let Some(time_ms) = comment["expand"]["offset_time"]
                .as_u64()
                .or_else(|| comment["offset_time"].as_u64())
                .filter(|&time| time <= MAX_OFFSET_MS)
            else {
                continue;
            };

            let content = &common["content"];
            let value = if content.is_object() {
                &content["text"]
            } else {
                content
            };
            let text = clean_control(&text(value));
            if text.is_empty()
                || text.chars().count() > 100
                || !self.seen.insert((time_ms, text.clone()))
            {
                continue;
            }
            self.items.push(Comment {
                at: time_ms as f64 / 1000.,
                text,
            });
            if self.items.len() >= MAX_COMMENTS {
                break;
            }
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_may_omit_has_more_and_uses_the_later_offset() {
        let mut cursor = String::new();
        let token = r#"{"end_offset_time":"1500","offset":9000}"#;
        let mut data = json!({
            "common_list_info": {"cursor": token},
            "extra": {"next_query_danmaku_list_time": "1000"}
        });
        assert_eq!(next_offset(&data, &mut cursor), Some(1500));
        assert_eq!(cursor, token);
        data["common_list_info"] = json!({"cursor": {"next_offset_time": 500}, "has_more": "YES"});
        assert_eq!(next_offset(&data, &mut cursor), Some(1000));
        assert_eq!(cursor, token);
        for flag in [json!(false), json!("0")] {
            data["common_list_info"]["has_more"] = flag;
            assert_eq!(next_offset(&data, &mut cursor), None);
        }
    }

    #[test]
    fn comments_filter_wrong_episodes_and_deduplicate_across_pages_by_millisecond() {
        let mut comments = Comments::default();
        let page = json!({"data_list": [
            {"comment": {"common": {"group_id": 9, "status": 1, "content": {"text": "好\n名字[笑哭]"}},
                         "expand": {"offset_time": 1050}, "offset_time": 2}},
            {"comment": {"common": {"group_id": "8", "status": 1, "content": "错集"}, "offset_time": 2}},
            {"comment": {"common": {"status": 0, "content": "不可见"}, "offset_time": 3}},
            {"comment": {"common": {"status": 1, "content": "缺时间"}}},
            {"comment": {"common": {"status": 1, "content": "超时"}, "offset_time": MAX_OFFSET_MS + 1}},
            {"comment": {"common": {"status": 1, "content": "字".repeat(101)}, "offset_time": 4}}
        ]});
        comments.append(&page, "9");
        let next = json!({"data_list": [
            {"comment": {"common": {"status": "1", "content": "好 名字[笑哭]"}, "offset_time": 1050}},
            {"comment": {"common": {"status": "1", "content": "好 名字[笑哭]"}, "offset_time": 1051}}
        ]});
        comments.append(&next, "9");
        assert_eq!(comments.items.len(), 2);
        assert_eq!(comments.items[0].text, "好 名字[笑哭]");
        assert_eq!(comments.items[0].at, 1.05);
        assert_eq!(comments.items[1].at, 1.051);
    }
}
