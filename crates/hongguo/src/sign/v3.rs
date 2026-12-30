//! Legacy v3 signing, metadata/catalogue signing and search requests.
//! Ported from app-source.js (GPL-3.0-only).
//! SPDX-License-Identifier: GPL-3.0-only
use super::aes::{AesV3, key_hash, xmxor};
use super::player::sign_player_with;
use super::{
    Proto, b64_encode, be32, encode_app_query, hex_lower, le32, md5, now_ms, now_secs,
    random_bytes, random_u32, read_u32_le, sm3,
};

#[derive(Clone, Debug)]
pub struct DeviceIdentity {
    pub device_id: String,
    pub iid: String,
    pub cdid: String,
}

#[derive(Clone)]
pub struct Process {
    pub nonce: String,
    pub started_ms: u64,
}

impl Process {
    pub fn new() -> Self {
        Self {
            nonce: super::b64url_nopad(&random_bytes::<18>()),
            started_ms: now_ms(),
        }
    }
}

impl Default for Process {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug)]
pub struct DeviceProfile {
    pub device_id: String,
    pub iid: String,
    pub cdid: String,
    pub version_code: String,
    pub version_name: String,
    pub channel: String,
}

#[derive(Clone, Debug)]
pub struct SignedRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
}

impl SignedRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

pub const UA_VIDEO: &str = "com.phoenix.read/71332 (Linux; U; Android 16; zh_CN; 25053RT47C; Build/BP2A.250605.031.A3; Cronet/TTNetVersion:04657795 2026-01-23 QuicVersion:c67e9834 2025-09-08)";
pub const UA_PLAYBACK: &str = "com.phoenix.read/74332 (Linux; U; Android 16; zh_CN; 25053RT47C; Build/BP2A.250605.031.A3; Cronet/TTNetVersion:04657795 2026-01-23 QuicVersion:c67e9834 2025-09-08)";
pub const UA_SEARCH: &str =
    "com.phoenix.read/73932 (Linux; U; Android 16; zh_CN; 25053RT47C; Build/BP2A.250605.031.A3)";
pub const UA_DETAIL: &str = "okhttp/4.12.0";

pub(super) const HASH_TABLE: [u32; 64] = [
    0xebb64faf, 0x7aadcc2, 0xcf3187bf, 0xe01138ff, 0x6d0bfcff, 0x5a30a3be, 0xb41ad638, 0x34180eb8,
    0xf233eb6f, 0xb1a584cc, 0xccc30dc7, 0x47d1db51, 0xd55653de, 0x70a84fa1, 0x57473c12, 0xf76f0288,
    0x2c077f0a, 0xda0dcad0, 0xfbb86f6c, 0xfdc4cf00, 0x688a020d, 0xe676c6a6, 0x8cd6338b, 0x1a3c8d0e,
    0xcce8b06b, 0x6ad0ed0b, 0xa0522717, 0xdc71ac83, 0x2285db71, 0xd5b4dda6, 0x736f8650, 0x6560306c,
    0x617ce2a6, 0xe423417e, 0xa40e143, 0x544e4032, 0x88dffb2a, 0x716c1ae0, 0x4c467a88, 0x5b23bb3,
    0xe1d0b866, 0xbaa3dcb8, 0xae3374d3, 0xc3381a50, 0x1702f75b, 0xfe6da368, 0xf0b4cf48, 0x4e0ffbb8,
    0x72aad10d, 0x26c53a3d, 0xf2bce0f6, 0xb4557581, 0x4a257fdd, 0x8c3182a2, 0xab0b3b86, 0x3d5dfb14,
    0x4f103634, 0xd37b52d7, 0x444eff16, 0xeb0a33d1, 0x6ca86f6e, 0x284ba7, 0x8387cfa, 0x5fb37586,
];

const BRANCH2_SV: [u32; 64] = [
    0xa7aefe20, 0x7149f1d6, 0x47e4ca07, 0xe9b58f67, 0x93b924de, 0xc614d0f5, 0x38afe0ef, 0xb2bbad73,
    0xe24444c3, 0x9d3aec9b, 0xdf7b37e4, 0xd8b16d40, 0xf8ac31b8, 0x76b9a90b, 0x31d833ee, 0x953fce64,
    0x353595a4, 0x4609c13b, 0x36925008, 0x8c6d0925, 0x5df5c177, 0x1cfbf52b, 0x8a4fa7f0, 0x114ca35e,
    0x8193f984, 0x7a7a8733, 0x316ab4d5, 0x3c20cfc9, 0xa6d84453, 0x3a18500c, 0x798ec47a, 0x97a76b28,
    0x66c4ff96, 0x51716443, 0xdd2fc3b, 0xb5696da7, 0xbbeb3ac5, 0x5c53d204, 0xd32608ce, 0x7279b9ec,
    0xf4188ecf, 0xf7d793db, 0x332cc491, 0xab76ae15, 0x9bebe727, 0x18a01384, 0x5be9f8a7, 0x5f90a754,
    0x39b663c0, 0x36673c83, 0x7c92f514, 0x9d7d94d7, 0xe2e8d9aa, 0x5f7e9ea9, 0x7abd4551, 0x569e05da,
    0x40a25632, 0x3df5a9a5, 0xbab37d80, 0x454286dc, 0x3f5d4e78, 0x3d7b75d, 0xb1fe4af7, 0xa5ab26a3,
];

const BRANCH2_ORDERS_HEX: &str = "0f0704000908030a060b050d0e010c020f05080c0009020103070e060b0a0d04060500070c000a04080f010b0d09020e060b02050403080101070a000d0c090e0d070e0f0b0208030c0509010004060a0d0902060f0b0a040807000c0503010e0c090f07060f030e020d0405010b0a000c050a090e0802040407030f01060b000b0f0408020a0700090d06010e03050c0b060a0508020c03070f0e090d0001040906080f050800040a0b030d01020c0e090d0c0604070a03030f00080105020e01000d0f090a0b0e0402080703060c0501080a0c0f0905060b000304020e070d04080f000c0f0e0d0a01060207090503040205080d0b0a0606000e0f070c09030a08040f000b01060d0c0709030e05020a070b050f00020e0108030d0c0609040d070f08050f06040b0a0e0c090002030d0c020704010b0e0e08060f09050003";

pub(super) fn get_iv(mut value: u32, data: &[u8]) -> u32 {
    for (i, byte) in data.iter().enumerate() {
        if i & 1 == 0 {
            value = (value >> 4) ^ value ^ (value << 6) ^ (*byte as u32);
        } else {
            value = !((value >> 7) ^ value ^ ((*byte as u32) | (value << 12)));
        }
    }
    value
}

pub(super) fn sum_md5(data: &[u8]) -> u32 {
    let mut check = 0x20220420u32;
    for i in 0..12 {
        let byte = data[i] as u32;
        let temp = if i & 1 == 0 {
            (check >> 3) ^ check
        } else {
            (check >> 5) ^ check
        };
        check = if i & 1 == 0 {
            byte ^ (check << 7)
        } else {
            byte | (check << 11)
        };
        if i & 1 != 0 {
            check = !check;
        }
        check ^= temp;
    }
    (check | 4) ^ 0x1000000
}

fn md5_v3_step(kind: u8, a: u32, b: u32, c: u32, d: u32, m: u32, shift: u32, constant: u32) -> u32 {
    let f = match kind {
        0 => (b & c) | ((!b) & d),
        1 => (b & d) | (c & (!d)),
        2 => b ^ c ^ d,
        _ => c ^ (b | (!d)),
    };
    b.wrapping_add((a.wrapping_add(f).wrapping_add(m).wrapping_add(constant)).rotate_left(shift))
}

fn md5_sum_v3(message: &[u8], count_v2: u32, orders: &[u8], count_v1: u32) -> Vec<u8> {
    let sv: Vec<u32> = BRANCH2_SV
        .iter()
        .map(|v| v.rotate_right(count_v1 & 31))
        .collect();
    let mut start = [
        0x79e0f2fbu32.rotate_right(count_v2 & 31),
        0xc8b52570u32.rotate_right(count_v2 & 31),
        0xebc2f8cdu32.rotate_right(count_v2 & 31),
        0x7c104d93u32.rotate_right(count_v2 & 31),
    ];
    let end_count = count_v2.wrapping_add(6) & 255;
    let end = [
        0x19be4866u32.rotate_right(end_count & 31),
        0xe85986b4u32.rotate_right(end_count & 31),
        0xe19b326eu32.rotate_right(end_count & 31),
        0x71d1d7d4u32.rotate_right(end_count & 31),
    ];
    let mut m = [0u32; 16];
    for i in 0..16 {
        m[i] = read_u32_le(message, i * 4);
    }
    let (mut a, mut b, mut c, mut d) = (start[0], start[1], start[2], start[3]);
    let shifts = [
        [
            7u32, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
        ],
        [5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20],
        [4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23],
        [6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21],
    ];
    for kind in 0..4u8 {
        let offset = kind as usize * 16;
        for i in 0..16 {
            let phase = i & 3;
            let order = orders[offset + i] as usize;
            let next = match phase {
                0 => md5_v3_step(
                    kind,
                    a,
                    b,
                    c,
                    d,
                    m[order],
                    shifts[kind as usize][i],
                    sv[offset + i],
                ),
                1 => md5_v3_step(
                    kind,
                    d,
                    a,
                    b,
                    c,
                    m[order],
                    shifts[kind as usize][i],
                    sv[offset + i],
                ),
                2 => md5_v3_step(
                    kind,
                    c,
                    d,
                    a,
                    b,
                    m[order],
                    shifts[kind as usize][i],
                    sv[offset + i],
                ),
                _ => md5_v3_step(
                    kind,
                    b,
                    c,
                    d,
                    a,
                    m[order],
                    shifts[kind as usize][i],
                    sv[offset + i],
                ),
            };
            match phase {
                0 => a = next,
                1 => d = next,
                2 => c = next,
                _ => b = next,
            }
        }
    }
    let ret = [
        (start[0].wrapping_add(a)) ^ end[0],
        (start[1].wrapping_add(b)) ^ end[1],
        (start[2].wrapping_add(c)) ^ end[2],
        (start[3].wrapping_add(d)) ^ end[3],
    ];
    let mut out = Vec::with_capacity(20);
    for word in ret {
        out.extend_from_slice(&word.to_le_bytes());
    }
    out.extend_from_slice(&sum_md5(&out).to_le_bytes());
    out
}

fn branch2_f13(
    iv: u32,
    query_sm3: &[u8],
    body_md5: &[u8],
    ts_bytes: &[u8],
    khronos: u32,
) -> Vec<u8> {
    let v = ((iv & 13) as u32).wrapping_mul(86);
    let iv_v0 = (((v >> 15) & 255) + ((v >> 8) & 255)) as usize;
    let n1: u32 = [0x8980f29b, 0xeb549c7f, 0xb08726db, 0xd40cb5e6, 0xe8f559e4][iv_v0];
    let count_v1 = n1.wrapping_add(khronos).wrapping_add(1) & 255;
    let count_v2 = n1.wrapping_add(khronos);
    let shift = (count_v2.wrapping_add(5)) & 7;
    let seed = [0x84u32, 0x96, 0x77, 0x9d, 0xd4, 0x15, 0x0b, 0xf8];
    let mut pad = Vec::with_capacity(8);
    for value in seed {
        pad.push(((value | (value << 8)) >> shift) as u8);
    }
    let mut input = Vec::new();
    input.extend_from_slice(query_sm3);
    input.extend_from_slice(body_md5);
    input.extend_from_slice(ts_bytes);
    input.extend_from_slice(&pad);
    input.extend_from_slice(&[0xa0, 0x01, 0x00, 0x00]);
    let orders = super::hex_decode(BRANCH2_ORDERS_HEX).expect("branch orders");
    md5_sum_v3(
        &input,
        count_v2,
        &orders[iv_v0 * 64..(iv_v0 + 1) * 64],
        count_v1,
    )
}

pub fn hash_f13(query_sm3: &[u8], body_md5: &[u8], ts_bytes: &[u8], khronos: u32) -> Vec<u8> {
    let iv = get_iv(get_iv(get_iv(0x20230928, query_sm3), body_md5), ts_bytes);
    let low = iv & 15;
    let iv_v0 = ((low * 171) >> 9) as usize;
    let branch = low - iv_v0 as u32 * 3;
    if branch == 2 {
        return branch2_f13(iv, query_sm3, body_md5, ts_bytes, khronos);
    }
    if branch != 0 {
        let mut out = Vec::with_capacity(36);
        out.extend_from_slice(&query_sm3[..16]);
        out.extend_from_slice(body_md5);
        let mut input = Vec::new();
        input.extend_from_slice(query_sm3);
        input.extend_from_slice(body_md5);
        out.extend_from_slice(&sum_md5(&input).to_le_bytes());
        return out;
    }
    let iv_v1_list = [
        0xc4a78580u32,
        0xb3c0fd39,
        0xc58c5686,
        0xc9aa3ba7,
        0xf5a7adf2,
        0x963c2ed1,
    ];
    let iv_v1 = iv_v1_list[iv_v0];
    let count_v1 = iv_v1.wrapping_add(khronos).wrapping_add(1) & 255;
    let count_v2 = iv_v1.wrapping_add(khronos);
    let tt: Vec<u32> = HASH_TABLE
        .iter()
        .map(|v| v.rotate_right(count_v1 & 31))
        .collect();
    let n0 = (count_v2.wrapping_add(2)) & 7;
    let seed = [0xfa, 0x45, 0x61, 0xd7];
    let mut pad = Vec::new();
    for value in seed {
        pad.push(((value | (value << 8)) >> n0) as u8);
    }
    let mut data = Vec::new();
    data.extend_from_slice(query_sm3);
    data.extend_from_slice(body_md5);
    data.extend_from_slice(ts_bytes);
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
    let init: Vec<u32> = init_base
        .iter()
        .map(|v| v.rotate_right(count_v2 & 31))
        .collect();
    let chosen: [[usize; 11]; 6] = [
        [101, 5, 7, 6, 3, 2, 1, 0, 5, 4, 3],
        [96, 0, 6, 7, 5, 3, 2, 1, 5, 4, 4],
        [96, 7, 6, 2, 1, 4, 0, 5, 4, 3, 5],
        [99, 3, 6, 2, 4, 5, 1, 0, 0, 7, 6],
        [96, 0, 5, 6, 7, 3, 1, 2, 5, 4, 4],
        [100, 2, 0, 3, 5, 4, 6, 7, 2, 1, 5],
    ];
    let chosen = chosen[iv_v0];
    let mut d = init.clone();
    for i in 0..chosen[0] {
        let base = iv_v1.wrapping_add(i as u32);
        let n0v = di[(base & 127) as usize];
        let n1 = ((d[chosen[3]] ^ d[chosen[4]]) & d[chosen[1]]) ^ d[chosen[3]];
        let n2 = d[chosen[1]].rotate_left(26)
            ^ d[chosen[1]].rotate_left(21)
            ^ d[chosen[1]].rotate_left(7);
        let n4 = n0v
            .wrapping_add(n1)
            .wrapping_add(n2)
            .wrapping_add(tt[(base & 63) as usize])
            .wrapping_add(d[chosen[5]]);
        let n5 = d[chosen[2]].rotate_left(30)
            ^ d[chosen[2]].rotate_left(19)
            ^ d[chosen[2]].rotate_left(10);
        let n6 = (d[chosen[2]] & d[chosen[6]]) | ((d[chosen[2]] | d[chosen[6]]) & d[chosen[7]]);
        let n7 = n5.wrapping_add(n6);
        let old = d[chosen[9]];
        d.rotate_right(1);
        d[chosen[10]] = n7.wrapping_add(n4);
        d[chosen[8]] = old.wrapping_add(n4);
    }
    let mut ret = [0u32; 8];
    for i in 0..8 {
        ret[i] = d[i].wrapping_add(init[i]);
    }
    let mut folded = Vec::with_capacity(16);
    for i in 0..4 {
        folded.extend_from_slice(&(ret[i] ^ ret[i + 4]).to_be_bytes());
    }
    let check = sum_md5(&folded);
    let mut out = Vec::with_capacity(20);
    out.extend_from_slice(&folded);
    out.extend_from_slice(&check.to_le_bytes());
    out
}

fn reverse_bits(mut value: u8) -> u8 {
    let mut result = 0u8;
    for i in 0..8 {
        result = (result << 1) | ((value >> i) & 1);
    }
    result
}

fn rc4_gorgon(data: &[u8], key: &[u8]) -> Vec<u8> {
    let mut s = [0u8; 256];
    for (i, slot) in s.iter_mut().enumerate() {
        *slot = i as u8;
    }
    let mut j = 0usize;
    for i in 0..256 {
        j = (j + s[i] as usize + key[i % key.len()] as usize) & 255;
        s[i] = s[j];
    }
    let mut i = 0usize;
    let mut j = 0usize;
    let mut out = Vec::with_capacity(data.len());
    for value in data {
        i = i.wrapping_add(1) & 255;
        let x = s[i] as usize;
        j = j.wrapping_add(x) & 255;
        let y = s[j];
        s[i] = y;
        out.push(value ^ s[(y as usize + y as usize) & 255]);
    }
    out
}

pub fn x_gorgon(query: &str, body: Option<&[u8]>, timestamp: u32, random: u32) -> String {
    let mut input = Vec::with_capacity(20);
    input.extend_from_slice(&md5(query.as_bytes())[..4]);
    if let Some(body) = body {
        input.extend_from_slice(&md5(body)[..4]);
    } else {
        input.extend_from_slice(&[0u8; 4]);
    }
    input.extend_from_slice(&[0u8; 4]);
    input.extend_from_slice(&67503104u32.to_le_bytes());
    input.extend_from_slice(&timestamp.to_be_bytes());
    let key = [
        0x4a,
        0x40,
        0x16,
        ((random >> 8) & 255) as u8,
        0x47,
        0x6c,
        0x01,
        (random & 255) as u8,
    ];
    let mut out = rc4_gorgon(&input, &key);
    let len = out.len();
    for i in 0..len {
        let value = out[i].rotate_left(4);
        let next = if i + 1 < len { out[i + 1] } else { out[0] };
        out[i] = !(reverse_bits((next ^ value) & 255) ^ 20);
    }
    let mut result = vec![
        0x84,
        0x04,
        (random & 255) as u8,
        ((random >> 8) & 255) as u8,
        0x40,
        0x01,
    ];
    result.extend_from_slice(&out);
    hex_lower(&result)
}

pub fn helios(khronos: u32, random: u32) -> String {
    let mut data = Vec::new();
    data.extend_from_slice(&random.to_le_bytes());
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
    let mut queue: Vec<u64> = words[2..].to_vec();
    for i in 0..34u64 {
        let mut x8 = b8.rotate_right(8).wrapping_add(b0) ^ i;
        queue.push(x8);
        x8 ^= b0.rotate_right(61);
        table.push(x8);
        b0 = x8;
        b8 = queue.remove(0);
    }
    let text = format!("{khronos}-1588093228-8662");
    let fill = (16 - text.len() % 16) as u8;
    let pad_len = ((text.len() + 1 + 15) / 16) * 16;
    let mut pad = vec![fill; pad_len];
    pad[..text.len()].copy_from_slice(text.as_bytes());
    let mut output = random.to_le_bytes().to_vec();
    for at in (0..pad.len()).step_by(16) {
        let mut a = u64::from_le_bytes(pad[at..at + 8].try_into().unwrap());
        let mut b = u64::from_le_bytes(pad[at + 8..at + 16].try_into().unwrap());
        for key in &table[..34] {
            b = key ^ a.wrapping_add(b.rotate_right(8));
            a = b ^ a.rotate_right(61);
        }
        output.extend_from_slice(&a.to_le_bytes());
        output.extend_from_slice(&b.to_le_bytes());
    }
    b64_encode(&output)
}

pub fn branch_of(url: &str, body: Option<&[u8]>, khronos: u32) -> u32 {
    let query = url.split_once('?').map(|x| x.1).unwrap_or("");
    let body_md5 = body.map(md5).unwrap_or([0u8; 16]);
    let q = sm3(query.as_bytes());
    let iv = get_iv(
        get_iv(get_iv(0x20230928, &q), &body_md5),
        &khronos.to_le_bytes(),
    );
    let low = iv & 15;
    let iv_v0 = (low * 171) >> 9;
    low - iv_v0 * 3
}

pub(super) fn device_proto(device_id: &str, process: &Process) -> Vec<u8> {
    let mut p = Proto::new();
    p.sint(1, 1);
    p.sint(2, 2);
    p.utf8(3, "8662");
    p.utf8(4, device_id);
    p.utf8(5, &process.nonce);
    p.utf8(6, "!noperm!");
    p.sint(7, -888888);
    p.sint(8, -888888);
    p.sint(9, 3);
    p.sint(10, -888888);
    p.utf8(11, "!notset!");
    p.utf8(12, "Asia/Shanghai,8");
    p.utf8(13, "zh_CN");
    p.sint(14, 4);
    for tag in 16..22 {
        p.float(tag, 0.0);
    }
    p.utf8(22, "16");
    p.sint(23, 41);
    p.sint(24, 36);
    for tag in 25..29 {
        p.sint(tag, process.started_ms as i64);
    }
    p.sint(29, -1);
    p.utf8(30, "25053RT47C");
    p.utf8(31, "Redmi");
    p.utf8(32, "25053RT47C");
    p.utf8(33, "25053RT47C");
    p.utf8(34, "Xiaomi");
    p.utf8(35, "Redmi");
    p.utf8(36, "Redmi");
    p.sint(38, 31);
    p.into_bytes()
}

pub fn build_medusa(
    url: &str,
    body: Option<&[u8]>,
    khronos: u32,
    device: &DeviceProfile,
    process: &Process,
    random: u32,
) -> String {
    build_medusa_values(
        url,
        body,
        khronos,
        device,
        process,
        random_u32(),
        random_u32(),
        random_u32(),
        random,
        random_u32(),
        now_secs(),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn build_medusa_values(
    url: &str,
    body: Option<&[u8]>,
    khronos: u32,
    device: &DeviceProfile,
    process: &Process,
    message_rand: u32,
    env_launch_rand: u32,
    env_pid_rand: u32,
    random: u32,
    xm_rand: u32,
    now: u64,
) -> String {
    let query = url.split_once('?').map(|x| x.1).unwrap_or("");
    let body_md5 = body.map(md5).unwrap_or([0u8; 16]);
    let query_sm3 = sm3(query.as_bytes());
    let ts = khronos.to_le_bytes();
    let query_body_ts = hash_f13(&query_sm3, &body_md5, &ts, khronos);
    let mut nested = Proto::new();
    nested.sint(1, 111);
    nested.sint(2, 10);
    nested.sint(3, 694367);
    nested.sint(5, 586952199);
    let mut env = Proto::new();
    let env_launch = (((env_launch_rand as u64) * 21) >> 32) as i64 + 100;
    let env_pid = (((env_pid_rand as u64) * 2000) >> 32) as i64 + 10001;
    env.sint(1, env_launch);
    env.sint(2, 146331399);
    env.sint(3, 146331396);
    env.sint(5, 7);
    env.utf8(6, "v04.06.04.03-bugfix");
    env.sint(7, env_pid);
    env.message(12, &device_proto(&device.device_id, process));
    let mut env_ts = Proto::new();
    env_ts.sint(1, now as i64);
    env_ts.sint(2, -2);
    env_ts.sint(4, 200);
    env.message(13, &env_ts.into_bytes());
    env.utf8(14, &device.version_name);
    let mut query_hash_input = Vec::new();
    query_hash_input.extend_from_slice(query.as_bytes());
    query_hash_input.extend_from_slice(&body_md5);
    query_hash_input.extend_from_slice(b"none");
    let query_hash = sm3(&query_hash_input);
    let mut message = Proto::new();
    message.bytes(
        1,
        &super::hex_decode("f7e85ffad7d7dc3bd62ac87057cf6118").unwrap(),
    );
    message.sint(2, 3);
    message.sint(3, message_rand as i64);
    message.utf8(4, "8662");
    message.utf8(5, &device.device_id);
    message.utf8(6, "1588093228");
    message.utf8(7, &device.version_name);
    message.utf8(8, "v04.06.04-ml-android");
    message.sint(9, 67503104);
    message.bytes(10, &[0x40, 0x01, 0, 0, 0, 0, 0, 0]);
    message.sint(12, khronos as i64);
    message.bytes(13, &query_body_ts);
    message.bytes(14, &query_sm3[..6]);
    message.message(15, &nested.into_bytes());
    message.utf8(16, &process.nonce);
    message.sint(17, khronos as i64);
    message.bytes(19, &query_hash);
    message.utf8(20, "none");
    message.sint(21, 312);
    message.message(23, &env.into_bytes());
    message.utf8(
        24,
        "{\"cmr\":16777216,\"cmr2\":16777216,\"un_h\":1879194040,\"vpn\":0,\"kd\":0,\"fkd\":3672518972,\"pd\":-1872573247,\"dyn\":\"\",\"do\":0,\"tk\":true}",
    );
    let sign_key = super::hex_decode(
        "8ebdfa3806ecc5cee79423e6029ed82540bc2218bb7eae f71cb691f7aa8aa2f5"
            .replace(' ', "")
            .as_str(),
    )
    .unwrap();
    let (hash, seed) = key_hash(&sign_key, random);
    let mut transformed = vec![0x40, 0x01, 0, 0, 0, 0, 0, 0];
    transformed.extend_from_slice(&xmxor(&message.into_bytes(), &hash));
    transformed.reverse();
    for i in 0..transformed.len() {
        transformed[i] ^= seed[(3usize.wrapping_sub(i & 3))];
    }
    let check =
        ((query_sm3[0] & 63) as u32) << 14 | 0x18000001 | ((query_body_ts[0] & 63) as u32) << 8;
    let mut packed = vec![0x35];
    packed.extend_from_slice(&xm_rand.to_le_bytes());
    packed.extend_from_slice(&check.to_le_bytes());
    packed.extend_from_slice(&transformed);
    packed.push((random >> 16) as u8);
    packed.push((random >> 24) as u8);
    let key = super::hex_decode("f1593376766ea98d34f31b057a9d5be4").unwrap();
    let iv = super::hex_decode("1fe109a4125283f418de9e051a969e12").unwrap();
    let key: [u8; 16] = key.try_into().unwrap();
    let iv: [u8; 16] = iv.try_into().unwrap();
    let encrypted = AesV3::new(&key, khronos).encrypt(&packed, &iv);
    let version = super::hex_decode("03000000f7e85ffad7d7dc3bd62ac87057cf6118").unwrap();
    let mut prefix = Vec::with_capacity(20);
    for i in (0..20).step_by(4) {
        let word = read_u32_le(&version, i) ^ khronos;
        prefix.extend_from_slice(&word.to_le_bytes());
    }
    let mut out = prefix;
    out.push((random & 255) as u8);
    out.push(((random >> 8) & 255) as u8);
    out.push(0);
    out.push(1);
    out.extend_from_slice(&encrypted);
    b64_encode(&out)
}

fn device_pairs(profile: &DeviceProfile, base_version: bool) -> Vec<(&'static str, String)> {
    let (version_code, version_name, manifest, update, pv) = if base_version {
        (
            profile.version_code.clone(),
            profile.version_name.clone(),
            "71332".to_string(),
            "71332".to_string(),
            "71332".to_string(),
        )
    } else {
        (
            "73532".to_string(),
            "7.3.5.32".to_string(),
            "73532".to_string(),
            "73532".to_string(),
            "73532".to_string(),
        )
    };
    vec![
        ("ac", "wifi".into()),
        ("channel", "update_64".into()),
        ("aid", "8662".into()),
        ("app_name", "novelread".into()),
        ("version_code", version_code),
        ("version_name", version_name),
        ("device_platform", "android".into()),
        ("os", "android".into()),
        ("ssmix", "a".into()),
        ("device_type", "25053RT47C".into()),
        ("device_brand", "Redmi".into()),
        ("language", "zh".into()),
        ("os_api", "36".into()),
        ("os_version", "16".into()),
        ("manifest_version_code", manifest),
        ("resolution", "1280*2772".into()),
        ("dpi", "520".into()),
        ("update_version_code", update),
        ("host_abi", "arm64-v8a".into()),
        ("dragon_device_type", "phone".into()),
        ("pv_player", pv),
        ("compliance_status", "0".into()),
        ("need_personal_recommend", "1".into()),
        ("player_so_load", "1".into()),
        ("is_android_pad_screen", "0".into()),
        ("iid", profile.iid.clone()),
        ("device_id", profile.device_id.clone()),
        ("cdid", profile.cdid.clone()),
    ]
}

pub fn signed_search(
    keyword: &str,
    page: u32,
    cursor: Option<&SearchCursor>,
    profile: &DeviceProfile,
    process: &Process,
) -> SignedRequest {
    let khronos = now_secs() as u32;
    let ticket_base = now_ms();
    let mut base = device_pairs(profile, true);
    base.push(("query", keyword.chars().take(80).collect()));
    base.push(("count", "20".into()));
    base.push(("tab_type", "29".into()));
    base.push(("bookshelf_search_plan", "4".into()));
    base.push(("search_source", "1".into()));
    base.push(("tab_name", "feed".into()));
    base.push(("bookstore_tab", "16".into()));
    base.push(("use_correct", "true".into()));
    base.push(("user_is_login", "0".into()));
    if let Some(cursor) = cursor {
        if !cursor.search_id.is_empty() {
            base.push(("search_id", cursor.search_id.clone()));
        }
        if !cursor.passback.is_empty() {
            base.push(("passback", cursor.passback.clone()));
        }
    }
    let offset = cursor
        .and_then(|c| c.next_offset)
        .unwrap_or_else(|| ((page - 1) * 20) as u64);
    base.push(("offset", offset.to_string()));
    let mut request_ticket = ticket_base;
    let mut query = String::new();
    for n in 0..128 {
        request_ticket = ticket_base + n;
        let mut pairs = base.clone();
        pairs.push(("ts", khronos.to_string()));
        pairs.push(("_rticket", request_ticket.to_string()));
        query = super::encode_app_query(&pairs);
        let url = format!(
            "https://api5-normal-sinfonlinea.fqnovel.com/reading/bookapi/search/tab/v?{query}"
        );
        if branch_of(&url, None, khronos) == 0 {
            let mut headers = vec![
                ("User-Agent".to_string(), UA_SEARCH.to_string()),
                (
                    "Accept".to_string(),
                    "application/json; charset=utf-8,application/x-protobuf".to_string(),
                ),
                ("x-ss-req-ticket".to_string(), request_ticket.to_string()),
                ("x-tt-request-tag".to_string(), "t=0;n=0".to_string()),
                ("sdk-version".to_string(), "2".to_string()),
                ("passport-sdk-version".to_string(), "50561".to_string()),
                ("x-xs-from-web".to_string(), "0".to_string()),
                ("x-khronos".to_string(), khronos.to_string()),
                ("x-ladon".to_string(), b64_encode(&khronos.to_be_bytes())),
                ("x-argus".to_string(), b64_encode(&khronos.to_le_bytes())),
                (
                    "x-gorgon".to_string(),
                    x_gorgon(&query, None, khronos, random_u32() & 0xffff),
                ),
                ("x-helios".to_string(), helios(khronos, random_u32())),
                (
                    "x-medusa".to_string(),
                    build_medusa(&url, None, khronos, profile, process, random_u32()),
                ),
                ("x-tt-dt".to_string(), String::new()),
            ];
            headers.retain(|(k, _)| k != "Cookie");
            return SignedRequest {
                url,
                headers,
                body: None,
            };
        }
    }
    unreachable!("unable to generate search signature")
}

#[derive(Clone, Debug, Default)]
pub struct SearchCursor {
    pub search_id: String,
    pub passback: String,
    pub next_offset: Option<u64>,
}

pub fn signed_metadata(
    api_path: &str,
    values: &[(&str, String)],
    body: Option<&[u8]>,
    profile: &DeviceProfile,
    process: &Process,
) -> Option<SignedRequest> {
    const ALLOWED: [&str; 6] = [
        "/reading/distribution/category/landpage/v/",
        "/reading/bookapi/bookmall/cell/change/v",
        "/reading/bookapi/bookmall/cell/change/v1/",
        "/reading/bookapi/bookmall/tab/v1/",
        "/reading/user/celebrity/homepage/v1/",
        "/reading/user/celebrity/works/v1/",
    ];
    if !ALLOWED.contains(&api_path) {
        return None;
    }
    let khronos = now_secs() as u32;
    let ticket_base = now_ms();
    let mut query = String::new();
    let mut request_ticket = ticket_base;
    for n in 0..128 {
        request_ticket = ticket_base + n;
        let mut pairs: Vec<(&str, String)> = values.to_vec();
        pairs.extend(device_pairs(profile, false));
        pairs.push(("ts", khronos.to_string()));
        pairs.push(("_rticket", request_ticket.to_string()));
        query = super::encode_app_query(&pairs);
        let url = format!("https://api5-normal-sinfonlineb.fqnovel.com{api_path}?{query}");
        if branch_of(&url, body, khronos) == 0 {
            let mut headers = vec![
                ("User-Agent".to_string(), UA_VIDEO.replace("71332", "73532")),
                ("Accept".to_string(), "application/json".to_string()),
                ("Accept-Encoding".to_string(), "identity".to_string()),
                ("x-xs-from-web".to_string(), "0".to_string()),
                ("sdk-version".to_string(), "2".to_string()),
                ("x-ss-dp".to_string(), "8662".to_string()),
                ("x-tt-store-region".to_string(), "cn".to_string()),
                ("x-tt-store-region-src".to_string(), "did".to_string()),
                ("x-ss-req-ticket".to_string(), request_ticket.to_string()),
                ("x-khronos".to_string(), khronos.to_string()),
                (
                    "x-gorgon".to_string(),
                    x_gorgon(&query, body, khronos, random_u32() & 0xffff),
                ),
                ("x-ladon".to_string(), b64_encode(&khronos.to_be_bytes())),
                ("x-argus".to_string(), b64_encode(&khronos.to_le_bytes())),
                ("x-helios".to_string(), helios(khronos, random_u32())),
                (
                    "x-medusa".to_string(),
                    build_medusa(&url, body, khronos, profile, process, random_u32()),
                ),
                ("x-tt-dt".to_string(), String::new()),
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
    }
    None
}

pub fn tab_request(
    vid: &str,
    identity: &DeviceIdentity,
    api_base: &str,
    process: &Process,
) -> SignedRequest {
    let ticket = now_ms();
    let ts = ticket / 1000;
    let query = super::encode_app_query(&[
        ("aid", "8662".into()),
        ("app_name", "novelread".into()),
        ("version_code", "74332".into()),
        ("version_name", "7.4.3.32".into()),
        ("channel", "vivo_8662_64".into()),
        ("device_platform", "android".into()),
        ("device_type", "PGT-AN10".into()),
        ("os_version", "12".into()),
        ("update_version_code", "74332".into()),
        ("iid", identity.iid.clone()),
        ("cdid", identity.cdid.clone()),
        ("device_id", identity.device_id.clone()),
        ("video_id", vid.to_string()),
        ("video_id_type", "0".into()),
        ("device_level", "1".into()),
        ("need_all_video_definition", "1".into()),
        ("need_mp4_align", "0".into()),
        ("use_os_player", "0".into()),
        ("video_platform", "1024".into()),
        ("source", "0".into()),
        ("from_video_id", String::new()),
        ("ts", ts.to_string()),
        ("_rticket", ticket.to_string()),
    ]);
    let url = format!("{api_base}?{query}");
    let mut headers = vec![
        ("User-Agent".to_string(), UA_PLAYBACK.to_string()),
        (
            "Accept".to_string(),
            "application/json; charset=utf-8,application/x-protobuf".to_string(),
        ),
        (
            "Content-Type".to_string(),
            "application/json; charset=UTF-8".to_string(),
        ),
        ("sdk-version".to_string(), "2".to_string()),
        ("x-xs-from-web".to_string(), "0".to_string()),
        ("passport-sdk-version".to_string(), "5051452".to_string()),
        ("x-ss-dp".to_string(), "8662".to_string()),
    ];
    headers.extend(sign_player_with(&query, None, ts, None, None));
    let _ = process;
    SignedRequest {
        url,
        headers,
        body: None,
    }
}
