//! Anonymous device registration and cookie session.
//! Ported from playback-device.js/device-session.js (GPL-3.0-only).
use std::{
    fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::Arc,
};

use reqwest::{Client, Url, header};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{
    sync::{Mutex, OwnedMutexGuard},
    task::spawn_blocking,
};

use crate::Error;
use crate::sign::{
    UA_PLAYBACK, aes_cbc_encrypt_no_padding, hex_decode, hex_lower, md5_hex_upper, now_ms, pad16,
    random_bytes, sha512,
};

const REGISTER_URL: &str = "https://log5-applog-lf.fqnovel.com/service/2/device_register/?tt_data=a&cronet_version=8d40f833_2026-03-03&ttnet_version=4.2.243.31-douyin&use_store_region_cookie=1";
const KDF_SALT_HEX: &str = "4dd4c2e6b83162090e52b3c7a6733ba41cb2462b829ab58a196b39db57177524f49baf7f08e8d68d26a72e37c1a95a2f1f05a51892aef2949732b62a38aadd58";

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CookieEntry {
    name: String,
    value: String,
    domain: String,
    path: String,
    expires: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Device {
    pub device_id: String,
    pub iid: String,
    pub cdid: String,
    cookie: String,
    pub created_at: u64,
    #[serde(default)]
    cookies: Vec<CookieEntry>,
}

pub(super) struct DeviceStore {
    path: PathBuf,
    client: Client,
    state: Arc<Mutex<Option<Device>>>,
}

fn uuid_v4() -> String {
    let mut bytes = random_bytes::<16>();
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15]
    )
}

fn response_id(response: &Value, name: &str) -> Option<String> {
    let preferred = response.get(format!("{name}_str"));
    let value = preferred
        .filter(|v| !v.is_null() && v.as_str() != Some(""))
        .or_else(|| response.get(name))?;
    let text = if let Some(number) = value.as_u64() {
        number.to_string()
    } else {
        value.as_str()?.to_string()
    };
    if (1..=30).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit()) {
        Some(text)
    } else {
        None
    }
}

fn registration_payload() -> (Value, String) {
    let now = now_ms();
    let cdid = uuid_v4();
    let header = json!({
        "display_name": "红果免费短剧",
        "update_version_code": 74332,
        "manifest_version_code": 74332,
        "app_version_minor": "7.4.3.32",
        "aid": 8662,
        "channel": "update_64",
        "package": "com.phoenix.read",
        "app_version": "7.4.3.32",
        "version_code": 74332,
        "sdk_version": "3.7.0-rc.34-fanqie-xiaoshuo",
        "sdk_target_version": 29,
        "git_hash": "3a88f4e",
        "os": "Android",
        "os_version": "16",
        "os_api": 36,
        "device_model": "25053RT47C",
        "device_brand": "Redmi",
        "device_manufacturer": "Redmi",
        "cpu_abi": "arm64-v8a",
        "release_build": "b5e187f",
        "density_dpi": 520,
        "display_density": "mdpi",
        "resolution": "1280x2772",
        "language": "zh",
        "timezone": 8,
        "access": "wifi",
        "not_request_sender": 0,
        "carrier": "CHINA MOBILE",
        "mcc_mnc": "46000",
        "rom": "eng.root.20231116.160340",
        "rom_version": "W528JS release-keys",
        "cdid": cdid,
        "sig_hash": "56a962410c494bbaf0b58dba20cae56f",
        "openudid": hex_lower(&random_bytes::<8>()),
        "clientudid": uuid_v4(),
        "ipv6_list": [],
        "region": "CN",
        "tz_name": "Asia/Shanghai",
        "tz_offset": 28800,
        "sim_region": "cn",
        "sim_serial_number": [],
        "oaid_may_support": false,
        "req_id": uuid_v4(),
        "device_platform": "android",
        "custom": {
            "account_region_src": "fallback",
            "account_region": "cn",
            "host_bit": 64,
            "dragon_device_type": "phone"
        },
        "pre_installed_channel": "",
        "apk_first_install_time": now,
        "is_system_app": 0,
        "sdk_flavor": "china",
        "guest_mode": 0
    });
    let body = json!({"magic_tag":"ss_app_log","header":header,"_gen_time":now});
    (body, cdid)
}

fn encrypt_registration(body: &Value) -> Result<Vec<u8>, Error> {
    let compressed = super::gzip_json(body)?;
    let random = random_bytes::<32>();
    let salt = hex_decode(KDF_SALT_HEX).ok_or(Error::Shape)?;
    let inner = sha512(&random);
    let mut kdf = Vec::with_capacity(64 + salt.len());
    kdf.extend_from_slice(&inner);
    kdf.extend_from_slice(&salt);
    let derived = sha512(&kdf);
    let key: [u8; 16] = derived[..16].try_into().map_err(|_| Error::Shape)?;
    let iv: [u8; 16] = derived[16..32].try_into().map_err(|_| Error::Shape)?;
    let compressed_hash = sha512(&compressed);
    let mut plaintext = Vec::with_capacity(64 + compressed.len());
    plaintext.extend_from_slice(&compressed_hash);
    plaintext.extend_from_slice(&compressed);
    let padded = pad16(&plaintext);
    let encrypted = aes_cbc_encrypt_no_padding(&key, &iv, &padded);
    let mut data = hex_decode("746305100000").ok_or(Error::Shape)?;
    data.extend_from_slice(&random);
    data.extend_from_slice(&encrypted);
    Ok(data)
}

fn sanitize_cookie(raw: &str, iid: &str) -> String {
    let clean = raw
        .split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty() && !part.to_ascii_lowercase().starts_with("ttreq="))
        .collect::<Vec<_>>()
        .join("; ");
    if clean.is_empty() {
        format!("store-region=cn-bj; store-region-src=did; install_id={iid}")
    } else {
        clean
    }
}

fn parse_set_cookies(headers: &header::HeaderMap, default_domain: &str) -> Vec<CookieEntry> {
    let now = now_ms() / 1000;
    let mut out = Vec::new();
    for value in headers.get_all(header::SET_COOKIE) {
        let Ok(raw) = value.to_str() else { continue };
        let mut parts = raw.split(';');
        let Some(first) = parts.next() else { continue };
        let Some((name, value)) = first.split_once('=') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() || name.eq_ignore_ascii_case("ttreq") {
            continue;
        }
        let mut domain = default_domain.to_string();
        let mut path = "/".to_string();
        let mut expires = None;
        for attr in parts {
            let attr = attr.trim();
            if attr.is_empty() {
                continue;
            }
            let Some((key, value)) = attr.split_once('=') else {
                continue;
            };
            match key.trim().to_ascii_lowercase().as_str() {
                "domain" => domain = value.trim().trim_start_matches('.').to_string(),
                "path" => path = value.trim().to_string(),
                "max-age" => {
                    if let Ok(seconds) = value.trim().parse::<i64>() {
                        expires = Some(if seconds <= 0 {
                            0
                        } else {
                            now.saturating_add(seconds as u64)
                        });
                    }
                }
                "expires" => {
                    // Relative expiry is uncommon here; Max-Age covers upstream sessions.
                    let _ = value;
                }
                _ => {}
            }
        }
        out.push(CookieEntry {
            name: name.to_string(),
            value: value.trim().to_string(),
            domain,
            path,
            expires,
        });
    }
    out
}

fn load_device(path: &Path) -> Option<Device> {
    let raw = fs::read_to_string(path).ok()?;
    let device: Device = serde_json::from_str(&raw).ok()?;
    let valid_id = |s: &str| (10..=30).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    if valid_id(&device.device_id) && valid_id(&device.iid) && !device.cdid.is_empty() {
        Some(device)
    } else {
        None
    }
}

fn save_device(path: &Path, device: &Device) -> Result<(), Error> {
    if let Some(dir) = path.parent() {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(|_| Error::App("无法创建设备资料目录".into()))?;
    }
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    let raw = serde_json::to_vec_pretty(device).map_err(|_| Error::Shape)?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|_| Error::App("无法保存设备资料".into()))?;
    file.write_all(&raw)
        .and_then(|_| file.sync_all())
        .map_err(|_| Error::App("无法保存设备资料".into()))?;
    drop(file);
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600)).ok();
    fs::rename(&tmp, path).map_err(|_| Error::App("无法保存设备资料".into()))
}

impl DeviceStore {
    pub fn new(data_dir: PathBuf, client: Client) -> Self {
        Self {
            path: data_dir.join("device.json"),
            client,
            state: Arc::new(Mutex::new(None)),
        }
    }

    pub async fn get(&self) -> Result<Device, Error> {
        let mut state = self.state.clone().lock_owned().await;
        if let Some(device) = state.as_ref() {
            return Ok(device.clone());
        }
        let path = self.path.clone();
        if let Some(device) = spawn_blocking(move || load_device(&path))
            .await
            .map_err(|_| Error::App("无法读取设备资料".into()))?
        {
            *state = Some(device.clone());
            return Ok(device);
        }
        self.register_and_save(state).await
    }

    pub async fn rotate(&self, previous: &str) -> Result<Device, Error> {
        let state = self.state.clone().lock_owned().await;
        if let Some(device) = state.as_ref()
            && device.device_id != previous
        {
            return Ok(device.clone());
        }
        self.register_and_save(state).await
    }

    async fn register_and_save(
        &self,
        mut state: OwnedMutexGuard<Option<Device>>,
    ) -> Result<Device, Error> {
        let device = self.register().await?;
        let path = self.path.clone();
        spawn_blocking(move || {
            save_device(&path, &device)?;
            *state = Some(device.clone());
            Ok(device)
        })
        .await
        .map_err(|_| Error::App("无法保存设备资料".into()))?
    }

    async fn register(&self) -> Result<Device, Error> {
        let (body, cdid) = registration_payload();
        let data = encrypt_registration(&body)?;
        let now = now_ms();
        let response = self
            .client
            .post(REGISTER_URL)
            .header(header::USER_AGENT, UA_PLAYBACK)
            .header(header::ACCEPT, "application/json")
            .header(header::CONTENT_TYPE, "application/octet-stream;tt-data=a")
            .header("log-encode-type", "gzip")
            .header("x-ss-dp", "8662")
            .header("x-ss-req-ticket", now.to_string())
            .header("x-vc-bdturing-sdk-version", "4.0.3.cn")
            .header("lc", "101")
            .header("sdk-version", "2")
            .header("passport-sdk-version", "5051452")
            .header("x-neptune", "-8|50:51:59:30:40:47:49:39")
            .header("x-ss-stub", md5_hex_upper(&data))
            .body(data)
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    Error::Timeout
                } else {
                    Error::Network
                }
            })?;
        let status = response.status().as_u16();
        if status != 200 {
            return Err(if matches!(status, 429) {
                Error::Busy
            } else {
                Error::Status(status)
            });
        }
        let cookies = parse_set_cookies(response.headers(), "fqnovel.com");
        let raw = response.text().await.map_err(|_| Error::Network)?;
        let value: Value = serde_json::from_str(&raw).map_err(|_| Error::Shape)?;
        if value.get("code").and_then(Value::as_i64).unwrap_or(0) != 0 {
            return Err(Error::App("匿名设备注册被上游拒绝".into()));
        }
        let device_id = response_id(&value, "device_id")
            .ok_or_else(|| Error::App("匿名设备注册未返回 device_id".into()))?;
        let iid = response_id(&value, "install_id")
            .ok_or_else(|| Error::App("匿名设备注册未返回 install_id".into()))?;
        let raw_cookie = cookies
            .iter()
            .map(|c| format!("{}={}", c.name, c.value))
            .collect::<Vec<_>>()
            .join("; ");
        let cookie = sanitize_cookie(&raw_cookie, &iid);
        let mut entries = cookies;
        if entries.is_empty() {
            for part in cookie.split(';') {
                if let Some((name, value)) = part.trim().split_once('=') {
                    for domain in ["fqnovel.com", "snssdk.com"] {
                        entries.push(CookieEntry {
                            name: name.to_string(),
                            value: value.to_string(),
                            domain: domain.to_string(),
                            path: "/".to_string(),
                            expires: None,
                        });
                    }
                }
            }
        }
        Ok(Device {
            device_id,
            iid,
            cdid,
            cookie,
            created_at: now_ms(),
            cookies: entries,
        })
    }

    pub async fn cookie_header(&self, url: &str) -> String {
        let Ok(parsed) = Url::parse(url) else {
            return String::new();
        };
        let host = parsed.host_str().unwrap_or_default();
        let path = parsed.path();
        let now = now_ms() / 1000;
        let state = self.state.lock().await;
        let Some(device) = state.as_ref() else {
            return String::new();
        };
        let mut parts = Vec::new();
        for cookie in &device.cookies {
            let domain_ok = host == cookie.domain || host.ends_with(&format!(".{}", cookie.domain));
            let path_ok = path.starts_with(&cookie.path);
            let live = cookie.expires.is_none_or(|expires| expires > now);
            if domain_ok && path_ok && live {
                parts.push(format!("{}={}", cookie.name, cookie.value));
            }
        }
        if parts.is_empty() {
            device.cookie.clone()
        } else {
            parts.join("; ")
        }
    }

    pub async fn update_cookies(&self, url: &Url, headers: &header::HeaderMap) {
        let updates = parse_set_cookies(headers, url.host_str().unwrap_or("fqnovel.com"));
        if updates.is_empty() {
            return;
        }
        let state = self.state.clone().lock_owned().await;
        let Ok(mut device) = OwnedMutexGuard::try_map(state, Option::as_mut) else {
            return;
        };
        let now = now_ms() / 1000;
        for update in updates {
            if update.expires == Some(0) {
                device.cookies.retain(|c| {
                    !(c.name == update.name && c.domain == update.domain && c.path == update.path)
                });
                continue;
            }
            if let Some(existing) = device.cookies.iter_mut().find(|c| {
                c.name == update.name && c.domain == update.domain && c.path == update.path
            }) {
                *existing = update;
            } else {
                device.cookies.push(update);
            }
        }
        device
            .cookies
            .retain(|c| c.expires.is_none_or(|expires| expires > now));
        device.cookie = device
            .cookies
            .iter()
            .map(|c| format!("{}={}", c.name, c.value))
            .collect::<Vec<_>>()
            .join("; ");
        let path = self.path.clone();
        let _ = spawn_blocking(move || save_device(&path, &device)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cookie_replacement_and_expiry_survive_ordered_writes() {
        let dir = std::env::temp_dir().join(format!("yingke-device-{}", uuid_v4()));
        let store = DeviceStore::new(dir.clone(), Client::new());
        *store.state.lock().await = Some(Device {
            device_id: "1234567890".into(),
            iid: "1234567891".into(),
            cdid: "test".into(),
            cookie: String::new(),
            created_at: 0,
            cookies: Vec::new(),
        });
        let url = Url::parse("https://example.invalid/").unwrap();
        let mut headers = header::HeaderMap::new();
        headers.append(header::SET_COOKIE, "a=1; Path=/".parse().unwrap());
        headers.append(header::SET_COOKIE, "b=2; Path=/".parse().unwrap());
        store.update_cookies(&url, &headers).await;
        assert_eq!(store.cookie_header(url.as_str()).await, "a=1; b=2");

        headers.clear();
        headers.append(header::SET_COOKIE, "a=3; Path=/".parse().unwrap());
        headers.append(header::SET_COOKIE, "b=; Path=/; Max-Age=0".parse().unwrap());
        store.update_cookies(&url, &headers).await;
        let saved = load_device(&store.path).unwrap();
        assert_eq!(saved.cookie, "a=3");
        assert_eq!(saved.cookies.len(), 1);
        assert_eq!(store.cookie_header(url.as_str()).await, saved.cookie);
        fs::remove_dir_all(dir).unwrap();
    }
}
