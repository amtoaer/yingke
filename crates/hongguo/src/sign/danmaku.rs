//! Comment/danmaku request signing. Ported from danmaku-sign.js.
//! SPDX-License-Identifier: GPL-3.0-only
use super::{
    aes_cbc_encrypt_no_padding, b64_encode, encode_plus_query, hex_decode, hex_lower, md5, pad16,
    push_varint, random_bytes, sm3,
};

const ARGUS_KEY_HEX: &str = "ac1adaae95a7af94a5114ab3b3a97dd80050aa0a39314c40528caec95256c28c";

pub fn new_device_id() -> String {
    let bytes = random_bytes::<8>();
    let raw = u64::from_be_bytes(bytes);
    (1_000_000_000_000_000_000u64 + (raw % 8_000_000_000_000_000_000u64)).to_string()
}

fn rotl64(value: u64, n: i32) -> u64 {
    let s = ((n % 64) + 64) % 64;
    value.rotate_left(s as u32)
}

fn rotr64(value: u64, n: i32) -> u64 {
    rotl64(value, -n)
}

fn reverse8(value: u8) -> u8 {
    let mut v = value;
    v = ((v & 0xF0) >> 4) | ((v & 0x0F) << 4);
    v = ((v & 0xCC) >> 2) | ((v & 0x33) << 2);
    v = ((v & 0xAA) >> 1) | ((v & 0x55) << 1);
    v
}

fn uvarint_bytes(value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    push_varint(&mut out, value);
    out
}

pub fn build_danmaku_query(stamp_ms: u64, device_id: &str, install_id: &str) -> String {
    let mut pairs: Vec<(&str, String)> = vec![
        ("aid", "8662".into()),
        ("app_name", "novelread".into()),
        ("version_code", "73532".into()),
        ("version_name", "7.3.5.32".into()),
        ("manifest_version_code", "73532".into()),
        ("update_version_code", "73532".into()),
        ("channel", "update_64".into()),
        ("device_platform", "android".into()),
        ("os", "android".into()),
        ("ssmix", "a".into()),
        ("device_type", "25053RT47C".into()),
        ("device_brand", "Redmi".into()),
        ("language", "zh".into()),
        ("os_api", "36".into()),
        ("os_version", "16".into()),
        ("resolution", "1280*2772".into()),
        ("dpi", "520".into()),
        ("ac", "wifi".into()),
        ("device_id", device_id.to_string()),
        ("iid", install_id.to_string()),
        ("_rticket", stamp_ms.to_string()),
    ];
    pairs.sort_by(|a, b| a.0.cmp(b.0));
    encode_plus_query(&pairs)
}

fn comment_xgorgon(raw_query: &str, stamp: u64, nonce: &[u8]) -> String {
    let head2 = ((nonce[0] % 7) + 1) << 5;
    let head3 = 0xE0 | (nonce[1] & 0x0F);
    let mut seed = [0u8; 20];
    let digest = md5(raw_query.as_bytes());
    seed[..4].copy_from_slice(&digest[..4]);
    seed[12..16].copy_from_slice(&[0, 1, 7, 4]);
    seed[16..20].copy_from_slice(&((stamp as u32) & 0xffff_ffff).to_be_bytes());
    let key = [0x4a, 0x00, 0x16, head3, 0x47, 0x6c, 0x00, head2];
    let mut box_ = [0u8; 256];
    for (i, slot) in box_.iter_mut().enumerate() {
        *slot = i as u8;
    }
    let mut j = 0usize;
    for i in 0..256 {
        j = (j + box_[i] as usize + key[i & 7] as usize) & 0xff;
        // The reference intentionally assigns instead of swapping.
        box_[i] = box_[j];
    }
    let mut j = 0usize;
    for offset in 0..20usize {
        let i = (offset + 1) & 0xff;
        j = (j + box_[i] as usize) & 0xff;
        box_[i] = box_[j];
        seed[offset] ^= box_[(box_[i] as usize + box_[j] as usize) & 0xff];
    }
    for i in 0..20 {
        seed[i] = (reverse8(seed[i].rotate_left(4) ^ seed[(i + 1) % 20])) ^ 0xEB;
    }
    let mut out = vec![0x84, 0x04, head2 as u8, head3, 0, 0];
    out.extend_from_slice(&seed);
    hex_lower(&out)
}

fn comment_ladon(aid: &str, timestamp: u64, prefix: &[u8]) -> String {
    let mut input = Vec::new();
    input.extend_from_slice(prefix);
    input.extend_from_slice(aid.as_bytes());
    let digest = hex_lower(&md5(&input)).into_bytes();
    let mut left = u64::from_le_bytes(digest[..8].try_into().unwrap());
    let mut right = u64::from_le_bytes(digest[8..16].try_into().unwrap());
    let mut queue = vec![
        u64::from_le_bytes(digest[16..24].try_into().unwrap()),
        u64::from_le_bytes(digest[24..32].try_into().unwrap()),
    ];
    let mut keys = Vec::with_capacity(34);
    for i in 0..34u64 {
        keys.push(left);
        let mixed = (rotr64(right, 8).wrapping_add(left)) ^ i;
        queue.push(mixed);
        left = mixed ^ rotl64(left, 3);
        right = queue.remove(0);
    }
    let text = format!("{timestamp}-1611921764-3019");
    let mut data = pad16(text.as_bytes());
    for offset in (0..data.len()).step_by(16) {
        let mut bl = u64::from_le_bytes(data[offset..offset + 8].try_into().unwrap());
        let mut br = u64::from_le_bytes(data[offset + 8..offset + 16].try_into().unwrap());
        for key in &keys {
            br = key ^ bl.wrapping_add(rotr64(br, 8));
            bl = br ^ rotl64(bl, 3);
        }
        data[offset..offset + 8].copy_from_slice(&bl.to_le_bytes());
        data[offset + 8..offset + 16].copy_from_slice(&br.to_le_bytes());
    }
    let mut out = prefix.to_vec();
    out.extend_from_slice(&data);
    b64_encode(&out)
}

fn comment_argus(raw_query: &str, timestamp: u64, nonce: &[u8]) -> String {
    let key = hex_decode(ARGUS_KEY_HEX).unwrap();
    let mut parts = Vec::new();
    let varint = |field: u64, value: u64, parts: &mut Vec<u8>| {
        parts.extend_from_slice(&uvarint_bytes(field * 8));
        parts.extend_from_slice(&uvarint_bytes(value));
    };
    let bytes_field = |field: u64, value: &[u8], parts: &mut Vec<u8>| {
        parts.extend_from_slice(&uvarint_bytes(field * 8 + 2));
        parts.extend_from_slice(&uvarint_bytes(value.len() as u64));
        parts.extend_from_slice(value);
    };
    varint(1, 0x20200929u64 * 2, &mut parts);
    varint(2, 2, &mut parts);
    varint(
        3,
        u32::from_le_bytes(nonce[6..10].try_into().unwrap()) as u64,
        &mut parts,
    );
    bytes_field(4, b"3019", &mut parts);
    bytes_field(6, b"1611921764", &mut parts);
    bytes_field(7, b"6.8.1.32", &mut parts);
    bytes_field(8, b"v04.07.01-ml-android", &mut parts);
    varint(9, 135135744, &mut parts);
    bytes_field(10, &[0u8; 8], &mut parts);
    varint(12, timestamp.wrapping_mul(2), &mut parts);
    let body_hash = sm3(&[0u8; 16]);
    let query_hash = sm3(raw_query.as_bytes());
    bytes_field(13, &body_hash[..6], &mut parts);
    bytes_field(14, &query_hash[..6], &mut parts);
    let mut nested = vec![0x08, (2 + (nonce[10] as usize % 49) * 2) as u8];
    for field in [2u64, 3, 4] {
        nested.extend_from_slice(&uvarint_bytes(field * 8));
        nested.extend_from_slice(&uvarint_bytes(1388734));
    }
    bytes_field(15, &nested, &mut parts);
    bytes_field(20, b"none", &mut parts);
    varint(21, 738, &mut parts);
    let mut data = pad16(&parts);
    let derived_input = [key.as_slice(), &[0x3c, 0xcc, 0x56, 0x7b], key.as_slice()].concat();
    let derived = sm3(&derived_input);
    let mut rounds = [0u64; 72];
    for i in 0..4 {
        rounds[i] = u64::from_le_bytes(derived[i * 8..i * 8 + 8].try_into().unwrap());
    }
    for i in 4..72usize {
        let mut mixed = rotr64(rounds[i - 1], 3) ^ rounds[i - 3];
        mixed ^= rotr64(mixed, 1);
        let bit = (0x3dc94c3a046d678bu64 >> ((i - 4) % 62)) & 1;
        rounds[i] = (!rounds[i - 4]) ^ mixed ^ bit ^ 3;
    }
    for offset in (0..data.len()).step_by(16) {
        let mut left = u64::from_le_bytes(data[offset..offset + 8].try_into().unwrap());
        let mut right = u64::from_le_bytes(data[offset + 8..offset + 16].try_into().unwrap());
        for round in rounds {
            let next = left ^ (rotl64(right, 1) & rotl64(right, 8)) ^ rotl64(right, 2) ^ round;
            left = right;
            right = next;
        }
        data[offset..offset + 8].copy_from_slice(&left.to_le_bytes());
        data[offset + 8..offset + 16].copy_from_slice(&right.to_le_bytes());
    }
    let xor = [0xD0u8, 0x4F, 0xFD, 0xFF, 0xD0, 0x4F, 0xFD, 0xFF];
    for i in 0..data.len() {
        data[i] ^= xor[i % 8];
    }
    let mut reversed = xor.to_vec();
    reversed.extend_from_slice(&data);
    reversed.reverse();
    let mut container_input = vec![0xA6, 0xE7, 0x83, 0xEE, 0x70, 0x01, 0x10, 0x09, 0x18];
    container_input.extend_from_slice(&reversed);
    container_input.extend_from_slice(&[0x56, 0x7B]);
    let container = pad16(&container_input);
    let aes_key: [u8; 16] = md5(&key[..16]);
    let aes_iv: [u8; 16] = md5(&key[16..]);
    let encrypted = aes_cbc_encrypt_no_padding(&aes_key, &aes_iv, &container);
    let mut out = vec![0x3C, 0xCC];
    out.extend_from_slice(&encrypted);
    b64_encode(&out)
}

pub fn sign_comment_headers(raw_query: &str, stamp: u64, nonce: &[u8]) -> Vec<(String, String)> {
    vec![
        ("X-Gorgon".into(), comment_xgorgon(raw_query, stamp, nonce)),
        ("X-Khronos".into(), stamp.to_string()),
        ("X-SS-Req-Ticket".into(), (stamp * 1000).to_string()),
        ("X-SS-STUB".into(), String::new()),
        ("X-Argus".into(), comment_argus(raw_query, stamp, nonce)),
        ("X-Ladon".into(), comment_ladon("8662", stamp, &nonce[2..6])),
    ]
}
