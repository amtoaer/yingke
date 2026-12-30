//! Comment/danmaku request signing. Ported from danmaku-sign.js.
//! SPDX-License-Identifier: GPL-3.0-only
use super::{
    Proto, aes_cbc_encrypt_no_padding, b64_encode, encode_plus_query, hex_decode, hex_lower, md5,
    pad16, sm3,
};

const ARGUS_KEY_HEX: &str = "ac1adaae95a7af94a5114ab3b3a97dd80050aa0a39314c40528caec95256c28c";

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
    seed[16..20].copy_from_slice(&(stamp as u32).to_be_bytes());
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
    for (offset, byte) in seed.iter_mut().enumerate() {
        let i = (offset + 1) & 0xff;
        j = (j + box_[i] as usize) & 0xff;
        box_[i] = box_[j];
        *byte ^= box_[(box_[i] as usize + box_[j] as usize) & 0xff];
    }
    for i in 0..20 {
        seed[i] = (seed[i].rotate_left(4) ^ seed[(i + 1) % 20]).reverse_bits() ^ 0xEB;
    }
    let mut out = vec![0x84, 0x04, head2, head3, 0, 0];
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
        let mixed = (right.rotate_right(8).wrapping_add(left)) ^ i;
        queue.push(mixed);
        left = mixed ^ left.rotate_left(3);
        right = queue.remove(0);
    }
    let text = format!("{timestamp}-1611921764-3019");
    let mut data = pad16(text.as_bytes());
    for offset in (0..data.len()).step_by(16) {
        let mut bl = u64::from_le_bytes(data[offset..offset + 8].try_into().unwrap());
        let mut br = u64::from_le_bytes(data[offset + 8..offset + 16].try_into().unwrap());
        for key in &keys {
            br = key ^ bl.wrapping_add(br.rotate_right(8));
            bl = br ^ bl.rotate_left(3);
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
    let mut parts = Proto::new();
    parts.varint(1, 0x20200929u64 * 2);
    parts.varint(2, 2);
    parts.varint(
        3,
        u32::from_le_bytes(nonce[6..10].try_into().unwrap()) as u64,
    );
    parts.utf8(4, "3019");
    parts.utf8(6, "1611921764");
    parts.utf8(7, "6.8.1.32");
    parts.utf8(8, "v04.07.01-ml-android");
    parts.varint(9, 135135744);
    parts.bytes(10, &[0u8; 8]);
    parts.varint(12, timestamp.wrapping_mul(2));
    let body_hash = sm3(&[0u8; 16]);
    let query_hash = sm3(raw_query.as_bytes());
    parts.bytes(13, &body_hash[..6]);
    parts.bytes(14, &query_hash[..6]);
    let mut nested = Proto::new();
    nested.varint(1, 2 + (u64::from(nonce[10]) % 49) * 2);
    for field in [2, 3, 4] {
        nested.varint(field, 1388734);
    }
    parts.message(15, &nested.into_bytes());
    parts.utf8(20, "none");
    parts.varint(21, 738);
    let mut data = pad16(&parts.into_bytes());
    let derived_input = [key.as_slice(), &[0x3c, 0xcc, 0x56, 0x7b], key.as_slice()].concat();
    let derived = sm3(&derived_input);
    let mut rounds = [0u64; 72];
    for i in 0..4 {
        rounds[i] = u64::from_le_bytes(derived[i * 8..i * 8 + 8].try_into().unwrap());
    }
    for i in 4..72usize {
        let mut mixed = rounds[i - 1].rotate_right(3) ^ rounds[i - 3];
        mixed ^= mixed.rotate_right(1);
        let bit = (0x3dc94c3a046d678bu64 >> ((i - 4) % 62)) & 1;
        rounds[i] = (!rounds[i - 4]) ^ mixed ^ bit ^ 3;
    }
    for offset in (0..data.len()).step_by(16) {
        let mut left = u64::from_le_bytes(data[offset..offset + 8].try_into().unwrap());
        let mut right = u64::from_le_bytes(data[offset + 8..offset + 16].try_into().unwrap());
        for round in rounds {
            let next =
                left ^ (right.rotate_left(1) & right.rotate_left(8)) ^ right.rotate_left(2) ^ round;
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
