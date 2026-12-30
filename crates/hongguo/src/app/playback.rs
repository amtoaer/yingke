//! App playback models and stream selection.
//! SPDX-License-Identifier: GPL-3.0-only
use reqwest::Method;
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};

use super::{AppSource, device::Device, gzip_json, nonempty, text};
use crate::sign::{
    DeviceIdentity, SignedRequest, UA_PLAYBACK, aes_cbc_decrypt_no_padding, b64_decode, hex_decode,
    now_ms, random_bytes, sha512, sign_playback_v5, tab_request,
};
use crate::{Codec, Error, Result, Stream};

const TAB_APIS: [&str; 3] = [
    "https://api5-normal-sinfonlineb.fqnovel.com/reading/bookapi/video_tab/multi_video_model/v1/",
    "https://api5-normal-hl.fqnovel.com/reading/bookapi/video_tab/multi_video_model/v1/",
    "https://api5-normal-lf.fqnovel.com/reading/bookapi/video_tab/multi_video_model/v1/",
];
const PLAYBACK_V5_API: &str =
    "https://api5-normal-sinfonlinea.fqnovel.com/novel/player/multi_video_model/player/v1";
const UA_PLAYBACK_V5: &str = "com.phoenix.read/74332 (Linux; U; Android 16; zh_CN; 25053RT47C; Build/BP2A.250605.031.A3; Cronet/TTNetVersion:8d40f833 2026-03-03 QuicVersion:21ac1950 2025-11-18)";
const KDF_SALT: &str = "4dd4c2e6b83162090e52b3c7a6733ba41cb2462b829ab58a196b39db57177524f49baf7f08e8d68d26a72e37c1a95a2f1f05a51892aef2949732b62a38aadd58";

impl AppSource {
    async fn play_model(&self, vid: &str) -> Result<Value> {
        let device = self.device().await?;
        if let Some(model) = self.play_model_v5(vid, device).await? {
            return Ok(model);
        }
        let device = self.device().await?;
        let identity = DeviceIdentity {
            device_id: device.device_id,
            iid: device.iid,
            cdid: device.cdid,
        };
        for base in TAB_APIS {
            let signed = tab_request(vid, &identity, base);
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
        let body = gzip_json(&json!({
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
        }))?;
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

    pub(super) async fn resolve_stream(&self, vid: &str, quality: u32) -> Result<Stream> {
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
                .and_then(b64_decode);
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
}

fn number(value: &Value) -> Option<u32> {
    value
        .as_u64()
        .map(|n| n as u32)
        .or_else(|| value.as_str().and_then(|s| s.parse().ok()))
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
    for (i, byte) in work.iter_mut().enumerate() {
        let old = *byte;
        let previous = if i & 1 == 1 { a } else { b };
        if i & 1 == 1 {
            a = old;
        } else {
            b = old;
        }
        let pop = i.count_ones() as u8;
        *byte = 0u8.wrapping_sub(21 + pop).wrapping_add(previous ^ old);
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
