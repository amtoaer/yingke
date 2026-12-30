//! Mobile protocol signing helpers ported from hongguo-open-player.
//! SPDX-License-Identifier: GPL-3.0-only
mod aes;
mod danmaku;
mod player;
mod v3;
mod v5;

pub use aes::{AesV3, AesV3V5};
pub use danmaku::{build_danmaku_query, new_device_id, sign_comment_headers};
pub use player::{sign_player, sign_player_with};
pub use v3::{
    DeviceIdentity, DeviceProfile, Process, SearchCursor, SignedRequest, UA_DETAIL, UA_PLAYBACK,
    UA_SEARCH, UA_VIDEO, branch_of, build_medusa, build_medusa_values, helios, signed_metadata,
    signed_search, tab_request, x_gorgon,
};
pub use v5::sign_playback_v5;

use base64::Engine;
use md5::Md5;
use sha2::{Digest, Sha512};
use sm3::Sm3;

pub fn md5(data: &[u8]) -> [u8; 16] {
    Md5::digest(data).into()
}

pub fn md5_hex_upper(data: &[u8]) -> String {
    hex_upper(&md5(data))
}

pub fn sm3(data: &[u8]) -> [u8; 32] {
    Sm3::digest(data).into()
}

pub fn sha512(data: &[u8]) -> [u8; 64] {
    Sha512::digest(data).into()
}

pub fn hex_lower(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn hex_upper(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02X}")).collect()
}

pub fn hex_decode(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    let bytes = text.as_bytes();
    for i in (0..bytes.len()).step_by(2) {
        let hi = (bytes[i] as char).to_digit(16)?;
        let lo = (bytes[i + 1] as char).to_digit(16)?;
        out.push(((hi << 4) | lo) as u8);
    }
    Some(out)
}

pub fn b64_encode(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}

pub fn b64_decode(text: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::STANDARD
        .decode(text)
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(text))
        .ok()
}

pub fn b64url_nopad(data: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(data)
}

pub fn random_bytes<const N: usize>() -> [u8; N] {
    use rand::RngCore;
    let mut out = [0u8; N];
    rand::thread_rng().fill_bytes(&mut out);
    out
}

pub fn random_u32() -> u32 {
    use rand::RngCore;
    rand::thread_rng().next_u32()
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub fn now_secs() -> u64 {
    now_ms() / 1000
}

pub fn le32(value: u32) -> [u8; 4] {
    value.to_le_bytes()
}

pub fn be32(value: u32) -> [u8; 4] {
    value.to_be_bytes()
}

pub fn read_u32_le(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap())
}

pub fn read_u32_be(data: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(data[at..at + 4].try_into().unwrap())
}

pub fn read_u64_le(data: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(data[at..at + 8].try_into().unwrap())
}

pub fn read_u64_be(data: &[u8], at: usize) -> u64 {
    u64::from_be_bytes(data[at..at + 8].try_into().unwrap())
}

pub fn xor_bytes(a: &[u8], b: &[u8]) -> Vec<u8> {
    a.iter()
        .enumerate()
        .map(|(i, x)| x ^ b[i % b.len()])
        .collect()
}

pub fn bxor(a: &[u8], b: &[u8]) -> Vec<u8> {
    a.iter().zip(b).map(|(x, y)| x ^ y).collect()
}

pub fn pad16(data: &[u8]) -> Vec<u8> {
    let padding = 16 - data.len() % 16;
    let mut out = Vec::with_capacity(data.len() + padding);
    out.extend_from_slice(data);
    out.resize(data.len() + padding, padding as u8);
    out
}

pub fn pad_no_padding(data: &[u8]) -> Vec<u8> {
    let padding = (16 - data.len() % 16) % 16;
    let mut out = Vec::with_capacity(data.len() + padding);
    out.extend_from_slice(data);
    out.resize(data.len() + padding, 0);
    out
}

pub fn aes_cbc_encrypt_no_padding(key: &[u8; 16], iv: &[u8; 16], data: &[u8]) -> Vec<u8> {
    use cbc::cipher::{BlockEncryptMut, KeyIvInit, block_padding::NoPadding};
    type Enc = cbc::Encryptor<::aes::Aes128>;
    let mut buffer = data.to_vec();
    let len = buffer.len();
    let cipher = Enc::new_from_slices(key, iv).expect("aes key/iv");
    cipher
        .encrypt_padded_mut::<NoPadding>(&mut buffer, len)
        .expect("cbc no padding")
        .to_vec()
}

pub fn aes_cbc_decrypt_no_padding(key: &[u8; 16], iv: &[u8; 16], data: &[u8]) -> Vec<u8> {
    use cbc::cipher::{BlockDecryptMut, KeyIvInit, block_padding::NoPadding};
    type Dec = cbc::Decryptor<::aes::Aes128>;
    let mut buffer = data.to_vec();
    let len = buffer.len();
    let cipher = Dec::new_from_slices(key, iv).expect("aes key/iv");
    cipher
        .decrypt_padded_mut::<NoPadding>(&mut buffer)
        .expect("cbc no padding")
        .to_vec()
}

pub struct Proto {
    out: Vec<u8>,
}

impl Proto {
    pub fn new() -> Self {
        Self { out: Vec::new() }
    }
    pub fn into_bytes(self) -> Vec<u8> {
        self.out
    }
    fn tag(&mut self, tag: u64, wire: u64) {
        push_varint(&mut self.out, (tag << 3) | wire);
    }
    pub fn varint(&mut self, tag: u64, value: u64) {
        self.tag(tag, 0);
        push_varint(&mut self.out, value);
    }
    pub fn sint(&mut self, tag: u64, value: i64) {
        self.tag(tag, 0);
        let zigzag = ((value << 1) ^ (value >> 63)) as u64;
        push_varint(&mut self.out, zigzag);
    }
    pub fn bytes(&mut self, tag: u64, value: &[u8]) {
        self.tag(tag, 2);
        push_varint(&mut self.out, value.len() as u64);
        self.out.extend_from_slice(value);
    }
    pub fn utf8(&mut self, tag: u64, value: &str) {
        self.bytes(tag, value.as_bytes());
    }
    pub fn string(&mut self, tag: u64, value: Option<&str>) {
        if let Some(value) = value
            && !value.is_empty()
        {
            self.utf8(tag, value);
        }
    }
    pub fn float(&mut self, tag: u64, value: f32) {
        self.tag(tag, 5);
        self.out.extend_from_slice(&value.to_le_bytes());
    }
    pub fn message(&mut self, tag: u64, value: &[u8]) {
        self.bytes(tag, value);
    }
}

pub fn push_varint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        if value < 0x80 {
            out.push(value as u8);
            break;
        }
        out.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
}

pub fn encode_component(input: &str) -> String {
    let mut out = String::new();
    for byte in input.as_bytes() {
        let c = *byte as char;
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~' | '*') {
            out.push(c);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn encode_query_plus(input: &str) -> String {
    let mut out = String::new();
    for byte in input.as_bytes() {
        let c = *byte as char;
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~') {
            out.push(c);
        } else if c == ' ' {
            out.push('+');
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn encode_app_query(pairs: &[(&str, String)]) -> String {
    pairs
        .iter()
        .map(|(key, value)| format!("{}={}", encode_component(key), encode_component(value)))
        .collect::<Vec<_>>()
        .join("&")
}

pub fn encode_plus_query(pairs: &[(&str, String)]) -> String {
    pairs
        .iter()
        .map(|(key, value)| format!("{}={}", encode_query_plus(key), encode_query_plus(value)))
        .collect::<Vec<_>>()
        .join("&")
}

pub fn query_param(query: &str, name: &str) -> Option<String> {
    query.split('&').find_map(|part| {
        let (key, value) = part.split_once('=').unwrap_or((part, ""));
        if key == name {
            Some(value.replace('+', " "))
        } else {
            None
        }
    })
}

pub fn u64_rol(value: u64, bits: u32) -> u64 {
    value.rotate_left(bits & 63)
}

pub fn u64_ror(value: u64, bits: u32) -> u64 {
    value.rotate_right(bits & 63)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_signature_vector() {
        let headers = sign_player_with(
            "aid=1967&device_id=test_device_id&iid=456&version_name=6.5.1.32",
            None,
            1700000000,
            Some(420072733),
            Some([1, 2, 3, 4]),
        );
        let get = |name: &str| {
            headers
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.as_str())
                .unwrap()
        };
        assert_eq!(get("x-ss-req-ticket"), "1700000000000");
        assert_eq!(get("x-khronos"), "1700000000");
        assert_eq!(
            get("x-ladon"),
            "AQIDBKM7Y7bWnOIUXmTybD6/MpGbuge4sBwUJsyHVivhtMsH"
        );
        assert_eq!(
            get("x-argus"),
            "8oHu8LnZm0OtJJIaSr1427D+yeH70h5aZTVjoSW7MfFi/hk1LhjTqsEEWYpwcHfK4/2SXuJxTtopRcPeHzVpeFpUD4B4yxEG7REejpCZ1OqeAaLsw/lMebwUjUHrUjnAZCKq0QyimnwdiTiYIsH3GfiK/xlPcFcARqwX7RkI1qnnWUgiJVDEacSm8yhBat6MvDVOa7+U2MgcLu7Q26pFzX8VX5F+ryP76ETs1nRGLmlhHkwyiKb6CETstvGQnJgocgZBNNvlHD2/P+4LWjFMvhNK"
        );
    }

    #[test]
    fn v3_gorgon_helios_and_f13_vectors() {
        assert_eq!(
            x_gorgon("aid=1&foo=bar", None, 1700000000, 4660),
            "840434124001fd0c66f1d9fe6cc91364e71df6105a4612699355"
        );
        assert_eq!(
            x_gorgon("aid=1&foo=bar", Some(b"hello"), 1700000000, 4660),
            "840434124001fd0c664bf0d4188c1364e71df6105a4612699355"
        );
        assert_eq!(
            helios(1700000000, 305419896),
            "eFY0EoRGGi2qBu2z7mg9cewQHxhl2JqeXVHnmakVf60TcY/S"
        );
        let q = sm3(b"aid=1&foo=bar");
        let b = md5(b"hello");
        let out = v3::hash_f13(&q, &b, &[3, 0, 0, 0], 1700000000);
        assert_eq!(hex_lower(&out), "8b433e282e66e945258ffb007aa133bd0c3d4490");
        assert_eq!(
            branch_of("https://x.test/p?aid=1&foo=bar", None, 1700000000),
            0
        );
    }

    #[test]
    fn v5_f13_and_carrier_vectors() {
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../../tests/fixtures/v5/signing-v5-f13.json"))
                .unwrap();
        for row in rows {
            let query: [u8; 32] = hex_decode(row["query"].as_str().unwrap())
                .unwrap()
                .try_into()
                .unwrap();
            let body: [u8; 16] = hex_decode(row["body"].as_str().unwrap())
                .unwrap()
                .try_into()
                .unwrap();
            let ts = row["ts"].as_u64().unwrap() as u32;
            let out = v5::hash_f13_v5(&query, &body, ts);
            assert_eq!(hex_lower(&out[..16]), row["digest"].as_str().unwrap());
            assert_eq!(out[16] & 0x24, 0x24);
        }
        let carriers: Vec<serde_json::Value> = serde_json::from_str(include_str!(
            "../../tests/fixtures/v5/signing-v5-carrier.json"
        ))
        .unwrap();
        for row in carriers {
            let key: [u8; 16] = hex_decode(row["key"].as_str().unwrap())
                .unwrap()
                .try_into()
                .unwrap();
            let iv: [u8; 16] = hex_decode(row["iv"].as_str().unwrap())
                .unwrap()
                .try_into()
                .unwrap();
            let source = hex_decode(row["source"].as_str().unwrap()).unwrap();
            let ts = row["ts"].as_u64().unwrap() as u32;
            let out = AesV3V5::new(&key, ts).encrypt(&source, &iv);
            assert_eq!(hex_lower(&out), row["encrypted"].as_str().unwrap());
        }
    }

    #[test]
    fn danmaku_vectors() {
        let raw = build_danmaku_query(1700000000000, "123456789012345678", "987654321098765432");
        assert_eq!(
            raw,
            "_rticket=1700000000000&ac=wifi&aid=8662&app_name=novelread&channel=update_64&device_brand=Redmi&device_id=123456789012345678&device_platform=android&device_type=25053RT47C&dpi=520&iid=987654321098765432&language=zh&manifest_version_code=73532&os=android&os_api=36&os_version=16&resolution=1280%2A2772&ssmix=a&update_version_code=73532&version_code=73532&version_name=7.3.5.32"
        );
        let nonce: [u8; 11] = hex_decode("0102030405060708090a0b")
            .unwrap()
            .try_into()
            .unwrap();
        let headers = sign_comment_headers(&raw, 1700000000, &nonce);
        let get = |name: &str| {
            headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str())
                .unwrap()
        };
        assert_eq!(
            get("X-Gorgon"),
            "840440e200005a8da572ff447dece3898d8546b77f6414c31a04"
        );
        assert_eq!(
            get("X-Ladon"),
            "AwQFBtpCvravpL/w/efFMzV997pnfrwAzFAlv0Cqi9J16ndL"
        );
        assert_eq!(
            get("X-Argus"),
            "PMxPj+JImxTKEfQuAsVmWpqWuth/l7isp2BMc/L+bYcWO30SMQpn57/rhSzCd7QxX9e/jcy8qtD/LGVWhxeGOsmgpCtnqr+NxHoCzMfZulSLiygRRy58wolcWKkI/Y9D8fRy4NPYyXpKudj/KDooU4m3uFRJLI2QJV90kUgOzCH5pT1j+Xf9o4gmQFyNhpm9ob9Xv0XK6aqyvX5qOfukYch5"
        );
    }

    #[test]
    fn v3_medusa_vector() {
        let device = DeviceProfile {
            device_id: "123456789012345678".into(),
            iid: "1".into(),
            cdid: "1".into(),
            version_code: "73932".into(),
            version_name: "7.3.9.32".into(),
            channel: "update_64".into(),
        };
        let process = Process {
            nonce: "AQEBAQEBAQEBAQEBAQEBAQEB".into(),
            started_ms: 1700000000000,
        };
        let r = 530242871;
        let out = build_medusa_values(
            "https://api5-normal-sinfonlinea.fqnovel.com/reading/bookapi/search/tab/v?aid=1&foo=bar",
            None,
            1700000000,
            &device,
            &process,
            r,
            r,
            r,
            r,
            r,
            1700000000,
        );
        assert_eq!(
            out,
            include_str!("../../tests/fixtures/v3-medusa.txt").trim()
        );
    }

    #[test]
    fn aes_v3_vector() {
        let key: [u8; 16] = hex_decode("000102030405060708090a0b0c0d0e0f")
            .unwrap()
            .try_into()
            .unwrap();
        let iv: [u8; 16] = hex_decode("101112131415161718191a1b1c1d1e1f")
            .unwrap()
            .try_into()
            .unwrap();
        let source = vec![0x41u8; 260];
        let out = AesV3::new(&key, 1700000000).encrypt(&source, &iv);
        assert_eq!(
            hex_lower(&out),
            "dc4141455141414141414141414143414161014551414141c161014151414340c141014541414341c161414151494341c141014141494140c1410141414143404161014141494140c1610145514943414161014551494141c161014541414340c141414541494340c141014151414340c1610141414141414141414151494340c1614145514143414161414551494340c161014541494141c1410141414941414141414551414340c161014151494140416101455149414141614145414941414161014551414340c16141454149414141614145514143414161414151414141c161414151414340c141014151414140416141414141414041414141414141414141414141"
        );
    }

    #[test]
    fn v3_helper_vectors() {
        assert_eq!(
            hex_lower(&aes::xmxor(
                &hex_decode("00112233445566778899aabbccddeeff").unwrap(),
                &[0x5a; 32]
            )),
            "8bc4cc3138cc50e7f0b6bf552413c23e"
        );
        let key =
            hex_decode("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f").unwrap();
        let (hash, seed) = aes::key_hash(&key, 530242871);
        assert_eq!(
            hex_lower(&hash),
            "f1a698bb756bad4b893750f3cf382d25ad8883d86bb546cfab22d8bc93afe3a8"
        );
        assert_eq!(hex_lower(&seed), "7e2ffbff");
        let mut p = Proto::new();
        p.sint(1, 1);
        p.sint(2, -2);
        p.utf8(3, "abc");
        p.bytes(4, &hex_decode("deadbeef").unwrap());
        p.float(5, 0.0);
        assert_eq!(
            hex_lower(&p.into_bytes()),
            "080210031a036162632204deadbeef2d00000000"
        );
        let process = Process {
            nonce: "AQEBAQEBAQEBAQEBAQEBAQEB".into(),
            started_ms: 1700000000000,
        };
        assert_eq!(
            hex_lower(&v3::device_proto("123456789012345678", &process)),
            "080210041a043836363222123132333435363738393031323334353637382a184151454241514542415145424151454241514542415145423208216e6f7065726d2138efc06c40efc06c480650efc06c5a08216e6f7473657421620f417369612f5368616e676861692c386a057a685f434e70088501000000008d01000000009501000000009d0100000000a50100000000ad0100000000b201023136b80152c00148c80180a0abfef962d00180a0abfef962d80180a0abfef962e00180a0abfef962e80101f2010a32353035335254343743fa01055265646d6982020a323530353352543437438a020a323530353352543437439202065869616f6d699a02055265646d69a202055265646d69b0023e"
        );
    }

    #[test]
    fn search_requests_use_the_combined_tab_and_matching_versions() {
        let profile = DeviceProfile {
            device_id: "7100000000000001".into(),
            iid: "7100000000000002".into(),
            cdid: "00000000-0000-4000-8000-000000000000".into(),
            version_code: "73932".into(),
            version_name: "7.3.9.32".into(),
            channel: "update_64".into(),
        };
        let process = Process {
            nonce: "AQEBAQEBAQEBAQEBAQEBAQEB".into(),
            started_ms: 1700000000000,
        };
        let signed = signed_search("贴地武夫", 1, None, &profile, &process);
        let query = signed.url.split_once('?').unwrap().1;
        assert!(query.contains("query=%E8%B4%B4%E5%9C%B0%E6%AD%A6%E5%A4%AB"));
        assert!(query.contains("tab_type=11"));
        assert!(query.contains("version_code=73932"));
        assert!(query.contains("manifest_version_code=73932"));
        assert!(query.contains("update_version_code=73932"));
        assert!(query.contains("pv_player=73932"));
    }
}
