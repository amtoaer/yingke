//! Playback 551 Argus/Ladon signing. Ported from playback-signature.js.
//! SPDX-License-Identifier: GPL-3.0-only
use super::{
    b64_encode, hex_decode, hex_lower, md5, pad16, query_param, random_bytes, random_u32,
    read_u64_le, sm3, u64_rol, u64_ror,
};

const LICENSE_ID: i64 = 1611921764;
const SIGN_KEY: &str = "fc78e0a9657a0c748ce51559903ccf03510e51d3cff232d71343e88a321c5304";
const AES_KEY: &str = "d31e3718288a1027baab59f146a09a9c";
const AES_IV: &str = "ea180a0336ed352fcd24e4d50018ae54";
const MAGIC8: [u8; 8] = [0xf2, 0xf7, 0xfc, 0xff, 0xf2, 0xf7, 0xfc, 0xff];
const TAIL9: [u8; 9] = [0xea, 0xfb, 0x2c, 0xfe, 0x85, 0x68, 0x51, 0x91, 0x54];

fn varint(value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    let mut n = value as u32 as u64;
    while n >= 128 {
        out.push((n as u8 & 127) | 128);
        n >>= 7;
    }
    out.push(n as u8);
    out
}

fn put_varint(tag: u64, value: u64, out: &mut Vec<u8>) {
    out.extend_from_slice(&varint(tag << 3));
    out.extend_from_slice(&varint(value));
}

fn put_bytes(tag: u64, value: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(&varint((tag << 3) | 2));
    out.extend_from_slice(&varint(value.len() as u64));
    out.extend_from_slice(value);
}

fn put_utf8(tag: u64, value: &str, out: &mut Vec<u8>) {
    put_bytes(tag, value.as_bytes(), out);
}

fn simon_expand(key: [u64; 4]) -> Vec<u64> {
    let mut expanded = key.to_vec();
    for i in 4..72usize {
        let mut tmp = u64_ror(expanded[i - 1], 3) ^ expanded[i - 3];
        tmp ^= u64_ror(tmp, 1);
        let bit = (0x3dc94c3a046d678bu64 >> ((i - 4) % 62)) & 1;
        expanded.push((!expanded[i - 4]) ^ tmp ^ bit ^ 3);
    }
    expanded
}

fn simon_encrypt(left: u64, right: u64, key: [u64; 4]) -> (u64, u64) {
    let mut x = left;
    let mut y = right;
    for round_key in simon_expand(key) {
        let previous = y;
        y = x ^ (u64_rol(y, 1) & u64_rol(y, 8)) ^ u64_rol(y, 2) ^ round_key;
        x = previous;
    }
    (x, y)
}

pub fn body_hash(stub_hex: &str) -> [u8; 6] {
    let hash = if stub_hex.is_empty() {
        sm3(&[0u8; 16])
    } else if stub_hex.len().is_multiple_of(2) && stub_hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        sm3(&hex_decode(stub_hex).unwrap_or_default())
    } else {
        sm3(&[])
    };
    hash[..6].try_into().unwrap()
}

fn query_hash(query: &str) -> [u8; 6] {
    let hash = if query.is_empty() {
        sm3(&[0u8; 16])
    } else {
        sm3(query.as_bytes())
    };
    hash[..6].try_into().unwrap()
}

fn argus_sign(
    query: &str,
    stub_hex: &str,
    ts: u64,
    aid: i64,
    license_id: i64,
    device_id: &str,
    install_id: &str,
    rand_field: i32,
) -> String {
    let mut bean = Vec::new();
    put_varint(1, 1077940818, &mut bean);
    put_varint(2, 2, &mut bean);
    put_varint(3, rand_field as u32 as u64, &mut bean);
    put_utf8(
        4,
        &if aid == 0 {
            "1967".into()
        } else {
            aid.to_string()
        },
        &mut bean,
    );
    put_utf8(5, device_id, &mut bean);
    put_utf8(
        6,
        &(if license_id == 0 {
            LICENSE_ID
        } else {
            license_id
        })
        .to_string(),
        &mut bean,
    );
    put_utf8(
        7,
        &query_param(query, "version_name").unwrap_or_default(),
        &mut bean,
    );
    put_utf8(8, "v04.04.05-ov-android", &mut bean);
    put_varint(9, 134744640, &mut bean);
    put_bytes(10, &[0u8; 8], &mut bean);
    put_varint(11, 0, &mut bean);
    put_varint(12, (ts << 1) as u32 as u64, &mut bean);
    put_bytes(13, &body_hash(stub_hex), &mut bean);
    put_bytes(14, &query_hash(query), &mut bean);
    let mut nested = Vec::new();
    put_varint(1, 1, &mut nested);
    put_varint(2, 1, &mut nested);
    put_varint(3, 1, &mut nested);
    put_varint(7, 0xc792eccc, &mut nested);
    put_bytes(15, &nested, &mut bean);
    put_utf8(16, install_id, &mut bean);
    put_utf8(20, "none", &mut bean);
    put_varint(21, 738, &mut bean);
    let mut nested2 = Vec::new();
    put_utf8(1, "NX551J", &mut nested2);
    put_varint(2, 8196, &mut nested2);
    put_varint(4, 0x80e0d800, &mut nested2);
    put_bytes(23, &nested2, &mut bean);
    put_varint(25, 2, &mut bean);

    let protobuf = pad16(&bean);
    let sign_key = hex_decode(SIGN_KEY).expect("sign key");
    let key = [
        read_u64_le(&sign_key, 0),
        read_u64_le(&sign_key, 8),
        read_u64_le(&sign_key, 16),
        read_u64_le(&sign_key, 24),
    ];
    let mut framed = Vec::with_capacity(8 + protobuf.len() + 9);
    framed.extend_from_slice(&MAGIC8);
    for chunk in protobuf.chunks_exact(16) {
        let left = u64::from_le_bytes(chunk[..8].try_into().unwrap());
        let right = u64::from_le_bytes(chunk[8..].try_into().unwrap());
        let (x, y) = simon_encrypt(left, right, key);
        framed.extend_from_slice(&x.to_le_bytes());
        framed.extend_from_slice(&y.to_le_bytes());
    }
    framed.extend_from_slice(&TAIL9);
    for i in 8..framed.len() {
        framed[i] ^= MAGIC8[i % 8];
    }
    let mut reversed = framed;
    reversed.reverse();
    reversed.extend_from_slice(b"ao");
    let padded = pad16(&reversed);
    let aes_key: [u8; 16] = hex_decode(AES_KEY).expect("aes key").try_into().unwrap();
    let aes_iv: [u8; 16] = hex_decode(AES_IV).expect("aes iv").try_into().unwrap();
    let cipher = super::aes_cbc_encrypt_no_padding(&aes_key, &aes_iv, &padded);
    let mut out = vec![0xf2, 0x81];
    out.extend_from_slice(&cipher);
    b64_encode(&out)
}

fn ladon_encrypt(ts: u64, license_id: i64, aid: i64, random_bytes: [u8; 4]) -> String {
    let aid_text = aid.to_string();
    let mut input = Vec::new();
    input.extend_from_slice(&random_bytes);
    input.extend_from_slice(aid_text.as_bytes());
    let digest = hex_lower(&md5(&input));
    let ascii = digest.into_bytes();
    let mut words = [0u64; 4];
    for i in 0..4 {
        words[i] = u64::from_le_bytes(ascii[i * 8..i * 8 + 8].try_into().unwrap());
    }
    let mut table = vec![words[0]];
    let mut queue = vec![words[2], words[3]];
    let mut b0 = words[0];
    let mut b8 = words[1];
    for i in 0..34u64 {
        let mut x8 = u64_ror(b8, 8).wrapping_add(b0) ^ i;
        queue.push(x8);
        x8 ^= u64_rol(b0, 3);
        table.push(x8);
        b0 = x8;
        b8 = queue.remove(0);
    }
    let text = format!(
        "{}-{}-{}",
        ts,
        if license_id == 0 {
            LICENSE_ID
        } else {
            license_id
        },
        aid_text
    );
    let padded = pad16(text.as_bytes());
    let mut out = Vec::with_capacity(padded.len());
    for chunk in padded.chunks_exact(16) {
        let mut a = u64::from_le_bytes(chunk[..8].try_into().unwrap());
        let mut b = u64::from_le_bytes(chunk[8..].try_into().unwrap());
        for key in &table[..34] {
            b = key ^ a.wrapping_add(u64_ror(b, 8));
            a = b ^ u64_rol(a, 3);
        }
        out.extend_from_slice(&a.to_le_bytes());
        out.extend_from_slice(&b.to_le_bytes());
    }
    let mut result = random_bytes.to_vec();
    result.extend_from_slice(&out);
    b64_encode(&result)
}

pub fn sign_player_with(
    query: &str,
    body: Option<&[u8]>,
    ts: u64,
    rand_field: Option<i32>,
    ladon_random: Option<[u8; 4]>,
) -> Vec<(String, String)> {
    let aid = query_param(query, "aid")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(1967);
    let stub = body
        .filter(|b| !b.is_empty())
        .map(|b| hex_lower(&md5(b)))
        .unwrap_or_default();
    let rand_field = rand_field.unwrap_or_else(|| {
        let bytes = random_bytes::<4>();
        i32::from_le_bytes(bytes)
    });
    let ladon_random = ladon_random.unwrap_or_else(|| random_bytes::<4>());
    let device_id = query_param(query, "device_id").unwrap_or_default();
    let mut headers = vec![
        ("x-ss-req-ticket".into(), (ts * 1000).to_string()),
        ("x-khronos".into(), ts.to_string()),
        (
            "x-ladon".into(),
            ladon_encrypt(ts, LICENSE_ID, aid, ladon_random),
        ),
        (
            "x-argus".into(),
            argus_sign(
                query, &stub, ts, aid, LICENSE_ID, &device_id, "", rand_field,
            ),
        ),
    ];
    if !stub.is_empty() {
        headers.push(("x-ss-stub".into(), stub));
    }
    headers
}

pub fn sign_player(query: &str, body: Option<&[u8]>, ts: u64) -> Vec<(String, String)> {
    sign_player_with(query, body, ts, None, None)
}

pub fn _unused(x: &[u8; 4]) -> u32 {
    u32::from_le_bytes(*x)
}

pub fn _unused_random() -> u32 {
    random_u32()
}
