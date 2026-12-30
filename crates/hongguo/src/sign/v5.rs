//! v04.10.03 mobile playback signing. Ported from v5-sign.js; the real-device
//! medusa layout follows openhongguo's sign/medusa_device.go.
//! SPDX-License-Identifier: GPL-3.0-only
use super::aes::{AesV3V5, key_hash, xmxor};
use super::v3::HASH_TABLE;
use super::v3::{Process, SignedRequest, get_iv, sum_md5};
use super::{
    Proto, b64_encode, bxor, encode_app_query, hex_decode, hex_lower, le32, md5, random_u32, sm3,
    u64_ror,
};
use sha2::{Digest, Sha256};
use std::sync::{
    OnceLock,
    atomic::{AtomicI64, Ordering},
};
use std::time::{SystemTime, UNIX_EPOCH};

const V5_MAGIC_HEX: &str = "2d4b4fca49750d433fb5ae2c226dcc56";
const V5_LICENSE: &str = "646637794";
const V5_SIGN_KEY_HEX: &str = "b23c2a470a20d105dc3f8c4438f8272ed46d6c89ffdcdedd5108698d26e9489d";

fn iv_of(query: &[u8; 32], body: &[u8; 16], ts: u32) -> u32 {
    get_iv(get_iv(get_iv(0x20230928, query), body), &le32(ts))
}

pub fn branch_v5(query_string: &str, body: Option<&[u8]>, ts: u32) -> u32 {
    let query = sm3(query_string.as_bytes());
    let digest = body.map(md5).unwrap_or([0u8; 16]);
    let low = iv_of(&query, &digest, ts) & 15;
    if low == 12 { 0 } else { 1 }
}

pub fn hash_f13_v5(query: &[u8; 32], body: &[u8; 16], ts: u32) -> [u8; 20] {
    assert_eq!(
        iv_of(query, body, ts) & 15,
        12,
        "v5 hash branch unsupported"
    );
    let iv_v1 = 0x9d4a97c2u32;
    let count = iv_v1.wrapping_add(ts);
    let tt: Vec<u32> = HASH_TABLE
        .iter()
        .map(|v| v.rotate_right(count.wrapping_add(1) & 31))
        .collect();
    let shift = (count.wrapping_add(2)) & 7;
    let seed = [0xfa, 0x45, 0x61, 0xd7];
    let mut pad = Vec::new();
    for value in seed {
        pad.push(((value | (value << 8)) >> shift) as u8);
    }
    let mut data = Vec::new();
    data.extend_from_slice(query);
    data.extend_from_slice(body);
    data.extend_from_slice(&le32(ts));
    data.extend_from_slice(&pad);
    data.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0x01, 0xa0]);
    let mut di = Vec::new();
    for chunk in data.chunks_exact(4) {
        di.push(u32::from_be_bytes(chunk.try_into().unwrap()));
    }
    let mut di0 = di[0];
    for i in 0..112 {
        let x = di[i + 1];
        let y = di[i + 14];
        let r1 = x.rotate_left(14) ^ x.rotate_left(25) ^ (x >> 3);
        let r2 = y.rotate_left(13) ^ y.rotate_left(15) ^ (y >> 10);
        let next = di0
            .wrapping_add(di[i + 9])
            .wrapping_add(r1)
            .wrapping_add(r2);
        di.push(next);
        di0 = x;
    }
    let init_base = [
        0x7aba4fc8u32,
        0x67166507,
        0x6403fa00,
        0x340f512f,
        984304912,
        3005047866,
        2874125293,
        2152413264,
    ];
    let initial: Vec<u32> = init_base
        .iter()
        .map(|v| v.rotate_right(count & 31))
        .collect();
    let chosen = [96usize, 1, 3, 4, 0, 6, 5, 2, 0, 7, 7];
    let mut d = initial.clone();
    for i in 0..chosen[0] {
        let base = iv_v1.wrapping_add(i as u32);
        let n1 = ((d[chosen[3]] ^ d[chosen[4]]) & d[chosen[1]]) ^ d[chosen[3]];
        let n2 = d[chosen[1]].rotate_left(26)
            ^ d[chosen[1]].rotate_left(21)
            ^ d[chosen[1]].rotate_left(7);
        let n4 = di[(base & 127) as usize]
            .wrapping_add(n1)
            .wrapping_add(n2)
            .wrapping_add(tt[(base & 63) as usize])
            .wrapping_add(d[chosen[5]]);
        let n5 = d[chosen[2]].rotate_left(30)
            ^ d[chosen[2]].rotate_left(19)
            ^ d[chosen[2]].rotate_left(10);
        let n6 = (d[chosen[2]] & d[chosen[6]]) | ((d[chosen[2]] | d[chosen[6]]) & d[chosen[7]]);
        let old = d[chosen[9]];
        d.rotate_right(1);
        d[chosen[10]] = n5.wrapping_add(n6).wrapping_add(n4);
        d[chosen[8]] = old.wrapping_add(n4);
    }
    let mut ret = [0u8; 32];
    for i in 0..8 {
        ret[i * 4..i * 4 + 4].copy_from_slice(&d[i].wrapping_add(initial[i]).to_be_bytes());
    }
    let folded = bxor(&ret[..16], &ret[16..]);
    let check = sum_md5(&folded) | 0x20;
    let mut out = [0u8; 20];
    out[..16].copy_from_slice(&folded);
    out[16..].copy_from_slice(&le32(check));
    out
}

fn value<'a>(values: &'a [(&str, String)], key: &str) -> &'a str {
    values
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v.as_str())
        .unwrap_or("")
}

const MEDUSA_ENV_CHANNEL: &str = "xiaomi_8662_64";
const MEDUSA_STATUS: i64 = 369;

struct MedusaDevice {
    app_version: String,
    model: String,
    brand: String,
    os_version: String,
    install_ms: i64,
    storage_gb: f32,
    storage_free_gb: f32,
    memory_gb: f32,
    memory_free_gb: f32,
}

fn medusa_device_of(values: &[(&str, String)], device_id: &str) -> Option<MedusaDevice> {
    let model = value(values, "device_type");
    if model.is_empty() {
        return None;
    }
    let digest = Sha256::digest(format!("medusa-device\0{device_id}").as_bytes());
    let pick = |index: usize, modulus: u32| -> u32 {
        u32::from_le_bytes(digest[index * 4..index * 4 + 4].try_into().unwrap()) % modulus
    };
    let storage_base = [106.83f32, 108.57, 229.36, 233.91, 487.62];
    let storage_gb = storage_base[pick(0, 5) as usize] + pick(1, 400) as f32 / 1000.;
    let memory_base = [5.37f32, 7.42, 11.18, 15.07];
    let memory_gb = memory_base[pick(2, 4) as usize] + pick(3, 90) as f32 / 1000.;
    const DAY: u32 = 24 * 60 * 60 * 1000;
    Some(MedusaDevice {
        app_version: value(values, "version_name").to_string(),
        model: model.to_string(),
        brand: value(values, "device_brand").to_string(),
        os_version: value(values, "os_version").to_string(),
        install_ms: 1_795_440_816_000 - DAY as i64 - pick(4, 20 * DAY) as i64,
        storage_gb,
        storage_free_gb: storage_gb * (0.25 + pick(5, 500) as f32 / 1000.),
        memory_gb,
        memory_free_gb: 0.35 + pick(6, 900) as f32 / 1000.,
    })
}

fn next_medusa_count() -> i64 {
    static INIT: OnceLock<()> = OnceLock::new();
    static COUNTER: AtomicI64 = AtomicI64::new(0);
    INIT.get_or_init(|| {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        COUNTER.store(20 + (nanos % 100) as i64, Ordering::Relaxed);
    });
    COUNTER.fetch_add(1, Ordering::Relaxed) + 1
}

fn medusa_text(out: &mut Proto, tag: u64, value: &str) {
    out.utf8(tag, if value.is_empty() { "!notset!" } else { value });
}

fn medusa_v5_device_block(
    device_id: &str,
    device: &MedusaDevice,
    launch_ms: i64,
    now_ms: i64,
) -> Vec<u8> {
    let mut out = Proto::new();
    out.sint(1, 1);
    out.utf8(3, "8662");
    out.utf8(4, device_id);
    out.utf8(5, "!notset!");
    out.utf8(6, "!noperm!");
    out.sint(7, -888888);
    out.sint(8, -888888);
    out.sint(9, 2);
    out.sint(10, -888888);
    out.utf8(11, "!notset!");
    out.utf8(12, "Asia/Shanghai,8");
    out.utf8(13, "zh_CN");
    out.sint(14, 8);
    out.float(16, device.storage_gb);
    out.float(17, device.storage_free_gb);
    out.float(18, device.memory_gb);
    out.float(19, device.memory_free_gb);
    out.float(20, device.storage_gb * 2.);
    out.float(21, device.storage_free_gb * 2.);
    medusa_text(&mut out, 22, &device.os_version);
    out.sint(23, 60);
    out.sint(24, 10);
    out.sint(25, device.install_ms);
    out.sint(26, launch_ms + 540);
    out.sint(27, device.install_ms);
    out.sint(28, now_ms);
    out.sint(29, 1);
    medusa_text(&mut out, 30, &device.model);
    medusa_text(&mut out, 31, &device.brand);
    out.utf8(32, "!notset!");
    out.utf8(33, "!notset!");
    out.utf8(34, "!notset!");
    medusa_text(&mut out, 35, &device.brand);
    out.utf8(36, "!notset!");
    out.sint(38, 3);
    out.sint(40, launch_ms);
    out.into_bytes()
}

fn medusa_v5_emulator_device(device_id: &str, launch_ms: i64) -> Vec<u8> {
    let mut out = Proto::new();
    out.sint(1, 1);
    out.utf8(3, "8662");
    out.utf8(4, device_id);
    for tag in 5..=40 {
        match tag {
            5 | 6 | 11..=13 | 15 | 22 | 30..=37 => out.utf8(tag, "!notset!"),
            7..=10 | 14 | 23..=25 | 27 | 29 | 38 => out.sint(tag, -999999),
            16..=21 => out.float(tag, -999999.),
            26 | 28 | 40 => out.sint(tag, launch_ms),
            _ => {}
        }
    }
    out.into_bytes()
}

fn medusa_v5_json() -> &'static str {
    r#"{"cmr":16777216,"cmr2":16777216,"un_h":2398682137,"vpn":0,"sts":27,"kd":0,"fkd":1963693275,"pd":1442983616,"lp":"2|520830913092|521433182354|2078052786776|1081701896","fl":"0|0|2523408538|2586339478|997724116|0|0|0|0|606600138","dyn":"","do":0,"tk":true}"#
}

fn medusa_v5(
    query_string: &str,
    body: Option<&[u8]>,
    ts: u32,
    values: &[(&str, String)],
    process: &Process,
) -> String {
    let query = sm3(query_string.as_bytes());
    let digest = body.map(md5).unwrap_or([0u8; 16]);
    let f13 = hash_f13_v5(&query, &digest, ts);
    let device_id = value(values, "device_id").to_string();
    let device = medusa_device_of(values, &device_id);
    let flags = if device.is_some() {
        [0u8; 8]
    } else {
        [0x08, 0, 0, 0, 0, 0, 0, 0]
    };
    let channel = {
        let channel = value(values, "channel");
        if channel.is_empty() {
            MEDUSA_ENV_CHANNEL.to_string()
        } else {
            channel.to_string()
        }
    };
    let launch_ms = process.started_ms as i64;
    let pid = 3000 + (process.started_ms % 25000) as i64;
    let ppid = 500 + ((process.started_ms / 25000) % 700) as i64;
    let message_rand = random_u32() & 0x7fff_ffff;
    let key_rand = random_u32() & 0x7fff_ffff;
    let packed_rand = random_u32() & 0x7fff_ffff;
    let now_ms_local = ts as i64 * 1000 + (message_rand % 1000) as i64;

    let mut counters = Proto::new();
    if device.is_some() {
        counters.sint(1, next_medusa_count());
        counters.sint(2, 5);
        counters.sint(3, 694367);
        counters.sint(5, 694367);
    } else {
        for tag in [1, 2, 3, 5] {
            counters.sint(tag, 694367);
        }
    }

    let mut env = Proto::new();
    env.utf8(6, "v04.10.03.04-bugfix");
    env.sint(7, pid);
    env.utf8(8, &channel);
    if let Some(device) = &device {
        env.sint(1, (ts as i64 - launch_ms / 1000).max(1));
        env.bytes(
            12,
            &medusa_v5_device_block(&device_id, device, launch_ms, now_ms_local),
        );
        env.bytes(13, &[]);
        env.utf8(
            14,
            if device.app_version.is_empty() {
                "!notset!"
            } else {
                &device.app_version
            },
        );
    } else {
        env.bytes(12, &medusa_v5_emulator_device(&device_id, launch_ms));
        env.bytes(13, &[]);
        env.utf8(14, "!notset!");
    }
    env.sint(15, ppid);
    env.sint(18, ts as i64 + 766_353_820);
    env.sint(19, ts as i64 + 16);
    env.sint(20, ts as i64 - 1_072_050_540);

    let mut message = Proto::new();
    message.bytes(1, &hex_decode(V5_MAGIC_HEX).unwrap());
    message.sint(2, 5);
    message.sint(3, message_rand as i64);
    message.utf8(4, "8662");
    message.utf8(5, &device_id);
    message.utf8(6, V5_LICENSE);
    if let Some(device) = &device {
        message.utf8(7, &device.app_version);
    }
    message.utf8(8, "v04.10.03-ml-android");
    message.sint(9, 0x040a0300);
    message.bytes(10, &flags);
    message.sint(12, ts as i64);
    message.bytes(13, &f13);
    message.bytes(14, &query[..6]);
    message.message(15, &counters.into_bytes());
    message.sint(17, ts as i64);
    message.utf8(20, "none");
    message.sint(21, MEDUSA_STATUS);
    message.message(23, &env.into_bytes());
    message.utf8(24, medusa_v5_json());
    let sign_key = hex_decode(V5_SIGN_KEY_HEX).unwrap();
    let (hash, seed) = key_hash(&sign_key, key_rand);
    let mut transformed = Vec::new();
    transformed.extend_from_slice(&flags);
    transformed.extend_from_slice(&xmxor(&message.into_bytes(), &hash));
    transformed.reverse();
    for i in 0..transformed.len() {
        transformed[i] ^= seed[3usize.wrapping_sub(i & 3)];
    }
    let check = 0x18000001u32 | (((query[0] & 63) as u32) << 14) | (((f13[0] & 63) as u32) << 8);
    let mut packed = vec![0xca];
    packed.extend_from_slice(&packed_rand.to_le_bytes());
    packed.extend_from_slice(&check.to_le_bytes());
    packed.extend_from_slice(&transformed);
    packed.push((key_rand >> 16) as u8);
    packed.push((key_rand >> 24) as u8);
    let key_a: [u8; 16] = md5(&sign_key[..16]);
    let iv = md5(&sign_key[16..32]);
    let encrypted = AesV3V5::new(&key_a, ts).encrypt(&packed, &iv);
    let mut prefix = Vec::new();
    prefix.extend_from_slice(&le32(5));
    prefix.extend_from_slice(&hex_decode(V5_MAGIC_HEX).unwrap());
    let ts_bytes = le32(ts);
    for i in 0..prefix.len() {
        prefix[i] ^= ts_bytes[i & 3];
    }
    let mut out = prefix;
    out.push((key_rand & 255) as u8);
    out.push(((key_rand >> 8) & 255) as u8);
    out.push(0);
    out.push(1);
    out.extend_from_slice(&encrypted);
    b64_encode(&out)
}

pub fn helios_v5(ts: u32, random: u32) -> String {
    let mut data = Vec::new();
    data.extend_from_slice(&le32(random));
    data.extend_from_slice(b"8662");
    let digest = md5(&data);
    let ascii = hex_lower(&digest).into_bytes();
    let mut words = Vec::new();
    for i in 0..4 {
        words.push(u64::from_le_bytes(
            ascii[i * 8..i * 8 + 8].try_into().unwrap(),
        ));
    }
    let mut table = vec![words[0]];
    let mut b0 = words[0];
    let mut b8 = words[1];
    let mut queue = words[2..].to_vec();
    for i in 0..34u64 {
        let mut x8 = u64_ror(b8, 8).wrapping_add(b0) ^ i;
        queue.push(x8);
        x8 ^= u64_ror(b0, 61);
        table.push(x8);
        b0 = x8;
        b8 = queue.remove(0);
    }
    let text = format!("{ts}-{V5_LICENSE}-8662");
    let fill = (16 - text.len() % 16) as u8;
    let pad_len = ((text.len() + 1 + 15) / 16) * 16;
    let mut pad = vec![fill; pad_len];
    pad[..text.len()].copy_from_slice(text.as_bytes());
    let mut output = le32(random).to_vec();
    for at in (0..pad.len()).step_by(16) {
        let mut a = u64::from_le_bytes(pad[at..at + 8].try_into().unwrap());
        let mut b = u64::from_le_bytes(pad[at + 8..at + 16].try_into().unwrap());
        for key in &table[..34] {
            b = key ^ a.wrapping_add(u64_ror(b, 8));
            a = b ^ u64_ror(a, 61);
        }
        output.extend_from_slice(&a.to_le_bytes());
        output.extend_from_slice(&b.to_le_bytes());
    }
    b64_encode(&output)
}

pub fn sign_playback_v5(
    base: &str,
    values: &[(&str, String)],
    body: Option<&[u8]>,
    now_ms: u64,
    process: &Process,
) -> Option<SignedRequest> {
    let ts = (now_ms / 1000) as u32;
    let mut entries: Vec<(&str, String)> = values.to_vec();
    let slot = match entries.iter().position(|(key, _)| *key == "_rticket") {
        Some(slot) => slot,
        None => {
            entries.push(("_rticket", String::new()));
            entries.len() - 1
        }
    };
    for offset in 0..1024u64 {
        entries[slot].1 = (now_ms + offset).to_string();
        let query = encode_app_query(&entries);
        if branch_v5(&query, body, ts) != 0 {
            continue;
        }
        let url = format!("{base}?{query}");
        let mut headers = vec![
            ("x-khronos".to_string(), ts.to_string()),
            ("x-helios".to_string(), helios_v5(ts, random_u32())),
            (
                "x-medusa".to_string(),
                medusa_v5(&query, body, ts, &entries, process),
            ),
        ];
        if let Some(body) = body {
            headers.push((
                "Content-Type".to_string(),
                "application/json; charset=utf-8".to_string(),
            ));
            headers.push(("x-ss-stub".to_string(), super::md5_hex_upper(body)));
        }
        return Some(SignedRequest {
            url,
            headers,
            body: body.map(|b| b.to_vec()),
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process() -> Process {
        Process {
            nonce: String::new(),
            started_ms: 1_794_000_000_000,
        }
    }

    #[test]
    fn playback_v5_keeps_the_ticket_slot() {
        let values = vec![
            ("a", "1".to_string()),
            ("_rticket", String::new()),
            ("device_id", "7100000000000001".to_string()),
        ];
        let signed = sign_playback_v5(
            "https://example.test/play",
            &values,
            Some(b"gzip bytes"),
            1_794_000_000_123,
            &process(),
        )
        .unwrap();
        let query = signed.url.split_once('?').unwrap().1;
        assert!(query.starts_with("a=1&_rticket="));
        assert!(query.ends_with("&device_id=7100000000000001"));
        assert_eq!(query.matches("_rticket=").count(), 1);
        assert!(signed.header("x-medusa").is_some());
        assert!(signed.header("x-helios").is_some());
        assert!(signed.header("x-ss-stub").is_some());

        let values = vec![
            ("a", "1".to_string()),
            ("device_id", "7100000000000001".to_string()),
        ];
        let signed = sign_playback_v5(
            "https://example.test/play",
            &values,
            Some(b"gzip bytes"),
            1_794_000_000_123,
            &process(),
        )
        .unwrap();
        let query = signed.url.split_once('?').unwrap().1;
        assert!(query.starts_with("a=1&device_id=7100000000000001&_rticket="));
    }

    #[test]
    fn medusa_device_is_stable_for_one_device() {
        let values = vec![
            ("device_type", "25053RT47C".to_string()),
            ("device_brand", "Redmi".to_string()),
            ("os_version", "16".to_string()),
            ("version_name", "7.4.3.32".to_string()),
        ];
        let first = medusa_device_of(&values, "208234124953465").unwrap();
        let second = medusa_device_of(&values, "208234124953465").unwrap();
        assert_eq!(first.model, "25053RT47C");
        assert_eq!(first.brand, "Redmi");
        assert_eq!(first.os_version, "16");
        assert_eq!(first.storage_gb, second.storage_gb);
        assert_eq!(first.install_ms, second.install_ms);
    }
}
