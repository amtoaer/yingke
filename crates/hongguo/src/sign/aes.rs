//! ByteDance AesV3/AesV3V5 signing carriers. Ported from app-source.js/v5-sign.js.
//! SPDX-License-Identifier: GPL-3.0-only
use std::sync::OnceLock;

use super::{b64_decode, md5, sm3, u64_rol, u64_ror, xor_bytes};

const SBOX_B64: &str = "+n0Ia5xZs0sEXznQOEqRmQBnpiCf9U2Ccybu3xhmgzOAAxn72f6uqqmwUsYL83klTni0NqxdGieeiNu9PGPsSRXBMB/cuFbUbM3KCUPINaPvHvSW0vwOcnuUhNHqRVpiAj/TEoE0K91+5ijypUYTATsh9mE3KSoN7Yyvv51cuyR2D3XkU4nhmI2xmmVwT1RMWKtub4sjxAcRDLrPoKSO2AU9FLLadMPX577Wf95IFj6FkKFVt3dCIsmGUC4X+WQxLJvxbRxEaOPpqJOXyzJX6+Vxaq3AzMfF/WAdoi1Hp+JRaV56zgpBtpWP97mH4DoGEIq1+FvV8LyS/3wvwugbQOwb2r26mJEMsiuDQTRn+wrYdrVGBVlhI3WQhyrjUBVMrLF5667llUcEaPCGPVGLD8qO5LlO8hKCvA7V9+8oJc9bXelqVQLhM76T5/WtnT45JKji+hdX0HoNCDDWuKON/QeaxB5uImSX0h2wv0VmP2zd2yeApxHcpsVS+MC2yFwAc2B7oBkTqsk1SEvTpM2fmfMQREBUfin0Bh+iq6EvPPavhWI2IX9e3yAas7Tm/3KEj2UmlFp36kN4x0rMLBRrxuh0U/zUHM4xcAMYjJY4MonxOl/X+alpt2M3WMI7w3HLnpIBigtNiJu7T21v4P6lSd5WFgntnMEt7oF92XzRLkJbTcGmXepE/UVOG6E/0YnhfS+q26utWcuxzpooyeD2cDlK1/8w9d28VzsRjbLuALbmGlp8+d7EzS6Au7lMpZ+ECMZvQmzwJ+eLOpxR+2chdUExp8ogQyq3v9l68rX4jCwjg0+PYKAEEzcU4wHFY2ZcdIHfWL1okD3SszT0GZMyKdZJrg1L2AeerB4tC0C4crp2EHGo5FYdSP7lwkeR2ocmnR+Ia8CYviUJlzOjhRZef9xuVOn3qcjow3fQgivsAmKKkg4+sA8F8/GWeDiGNhg8JM8KtFPMYWWkx5TVFX5t73kiNRJqjlIGVXtGZFCV4gzt0xcDopuZ6xz8r9Rzafpf9ywev8jh8592gHFIqpStZPuJxmDDMrNN0uBE3V+oscdoIzTJbRJ/t+sVvqnReJOgDJKk10fjisJwqyZBmnmn2BSFj8BvVtCMEbkuPOKdzw7eA11GPs04Qw8zWtkaZWwiO/wwpojqN6K0jY5RnNZA7vn4hPSul+nKCkVnVwQvg1zVxcSCtqORmB9KrJaBbssbCQivGJVJfVTt+hYxOtq4ZvWl8f4QAQZ0zGPffCgl9s6yT4vlvIdpu4YhBwA25wtQWZsc6GJYGWHyvSdeuh3mmUI9DSq13Fsp8C1MU3tqc04/df9LoTUXVXI5INOw/e8C7Hd+5CvbkMEFnnrUUmskEw==";
const V5_SBOX_HEX: &str = concat!(
    "53290fe9e51f316f90f74a7e034d367784ab49237cd0135cdc632c322fd3be0e2624a417ecd9151a7ff64f60730a87f9445ec6ada2f865d22b696c4188f24c0d",
    "f37b75510b939f6bc2fe6883e68bc8c722181ba0bdb08c9871b50c9a16b46eea8eed20ba4b8a14e0fcf1468dbbef05a93e5a9d7dcf06898635c1fd99f5de287a",
    "80c594daaab19b6279fbd75070cb52eb2555c456e39e7839853874e2f0013ac0b64742d8ca10e4b79c955de8b843ce4ed464a6a72ed508091c92e7b3eedd1e1d",
    "d12afac321618fa3d65f9167c982f43d66a53c6a1997585b346dbf9672ff37cdbc073b2dae11453304df00815476b2a13fccdb30b957a8acafe1274002485912",
    "38922563e36406d37a24100b7902a028044e218453c2a399199c9d13dc40c55ba67e502273850ebdc1a2e2188b8f2d9e3cb909b8c46a2a9f4a6dd93007eafa65",
    "b7b3a881aa908cc74f0ad76bbbb58617c37012ca05a469fd44e62eecf1e4272ce860c0ae5eadf99b20d8f0234174006f3f110d7657d01645d4eff8f71471cbfe",
    "1cb2f52648727bf3c9de55153e031b4d61757db63dbf7782eeafe9018a8891362fb14759ac32bab03b349aeb5a377c5156be4c8dfbe13a684bda39cf836697c8",
    "94545fe0f2491acea9fc6252f4ff1e0fe72bd2df6e67a7f635e5bcc6d1a5dd951d89960887a18eb40c785cdb1f80ed42299333ab98cdd67f316cd54346585dcc",
    "d759fb722789b08807cc0fda293f7e5e1819bb0353517020b31d3d00374952bea2c421e862040a9ec892a05b266b7a0d0cc316f483b81af39715657ffe32ad8d",
    "e0c13077646035236ee5363e5f900e9a7cf850a81cd9960b6df73317226f99eaa6fff15cec34acb98246639b918ab2851466a7cdfc4ad1b52c2ae95a58d3734e",
    "47ddd5b7560193f644ef9c408b7dee39b4d6aabf4de761e3252d4c7ba3843187745d55e6a5db05d42b45caed43c0c5d0b64bfa9d94a4a9d8f2f0e1a108dcfd28",
    "8fd2bc1fc7bd675412138169cb09249875ba3b68cfb11180afae104fc9789571c6dfce02413886796ae21e3c488cc21b9f423a066c2eabf98e2fdeeb5776e4f5",
    "d09a515ba58cbbab3e37b09fd4f6d9244df80512e84cd7956be301cf64f1429d58577cc241f3a2c655144f81aaf95a4e108da894b38970561ae9002619fbbac9",
    "1fa922ed202bfc62cb08e0de2a7f3631435f8b47c8a3c563b4db4071ce74c46da6fa696a9e282d1e825d663b93bfd56c48dce1884bb10fccea063929f746443f",
    "d830a4232e53da21a1f2d1bdfebc3a02c10a1b8ad31d04fd616590d272ac737e98eb33af60528716bee78ec0ee8699031177277d9cff32542c67caf5f4459168",
    "1335ae0e178f3409a7803db83892dde5b9b7f0c750e24aef077badd678a09b850b84ec1597e4963cb5e675df1c0d6fb618496ecd76c35c798325590c2fb27a5e",
);

fn sbox() -> &'static [u8] {
    static SBOX: OnceLock<Vec<u8>> = OnceLock::new();
    SBOX.get_or_init(|| b64_decode(SBOX_B64).expect("static sbox"))
}

fn v5_sbox() -> &'static [u8] {
    static SBOX: OnceLock<Vec<u8>> = OnceLock::new();
    SBOX.get_or_init(|| super::hex_decode(V5_SBOX_HEX).expect("static v5 sbox"))
}

fn matrix(bytes: &[u8; 16]) -> [[u8; 4]; 4] {
    let mut rows = [[0u8; 4]; 4];
    for (i, row) in rows.iter_mut().enumerate() {
        row.copy_from_slice(&bytes[i * 4..i * 4 + 4]);
    }
    rows
}

fn flat(rows: &[[u8; 4]; 4]) -> [u8; 16] {
    let mut out = [0u8; 16];
    for i in 0..4 {
        out[i * 4..i * 4 + 4].copy_from_slice(&rows[i]);
    }
    out
}

fn aes_mix(rows: &mut [[u8; 4]; 4]) {
    let xt = |x: u8| -> u8 { x.wrapping_shl(1) ^ if x & 0x80 != 0 { 0x1b } else { 0 } };
    for i in 0..4 {
        let t = rows[0][i] ^ rows[1][i] ^ rows[2][i] ^ rows[3][i];
        let u = rows[0][i];
        rows[0][i] ^= t ^ xt(rows[0][i] ^ rows[1][i]);
        rows[1][i] ^= t ^ xt(rows[1][i] ^ rows[2][i]);
        rows[2][i] ^= t ^ xt(rows[2][i] ^ rows[3][i]);
        rows[3][i] ^= t ^ xt(rows[3][i] ^ u);
    }
}

const V3_CON: [[usize; 4]; 4] = [[1, 0, 2, 3], [1, 3, 0, 2], [0, 1, 3, 2], [1, 0, 2, 3]];
const V3_CON2: [[usize; 4]; 4] = [[1, 0, 2, 3], [2, 0, 3, 1], [0, 1, 3, 2], [1, 0, 2, 3]];
const V3_ORDER: [[usize; 16]; 4] = [
    [0, 9, 14, 11, 4, 13, 2, 7, 8, 1, 6, 15, 12, 5, 10, 3],
    [0, 9, 14, 15, 4, 13, 2, 7, 8, 1, 6, 3, 12, 5, 10, 11],
    [0, 9, 14, 7, 4, 13, 2, 11, 8, 1, 6, 3, 12, 5, 10, 15],
    [0, 9, 14, 11, 4, 13, 2, 7, 8, 1, 6, 15, 12, 5, 10, 3],
];
const V3_INIT: [u32; 4] = [0xca025ddc, 0x823dc546, 0xc9420583, 0xc298225f];

pub struct AesV3 {
    box_: &'static [u8],
    con: [usize; 4],
    con2: [usize; 4],
    order: [usize; 16],
    keys: Vec<[u8; 4]>,
}

impl AesV3 {
    pub fn new(key: &[u8; 16], khronos: u32) -> Self {
        let word = (khronos & 3) as usize;
        let box_ = &sbox()[word * 256..(word + 1) * 256];
        let init = V3_INIT[word];
        let mut initial = [0u8; 16];
        for i in 0..4 {
            initial[i * 4..i * 4 + 4].copy_from_slice(&init.to_le_bytes());
        }
        let mut expanded = vec![0u8; 48];
        let mixed = xor_bytes(&initial, key);
        expanded[..16].copy_from_slice(&mixed);
        let mut rounds = 8u32;
        for i in 4..12usize {
            let at = 4 * (i - 1);
            let mut a = expanded[at];
            let mut b = expanded[at + 1];
            let mut c = expanded[at + 2];
            let mut d = expanded[at + 3];
            if i & 3 == 0 {
                let t = ((init.wrapping_shr(rounds & 24) ^ box_[b as usize] as u32) & 255) as u8;
                let old_a = a;
                a = t;
                let old_b = b;
                b = box_[c as usize];
                let old_c = c;
                c = box_[d as usize];
                d = box_[old_a as usize];
                let _ = (old_b, old_c);
            }
            rounds = rounds.wrapping_add(2);
            expanded[at + 4] = a ^ expanded[at - 12];
            expanded[at + 5] = b ^ expanded[at - 11];
            expanded[at + 6] = c ^ expanded[at - 10];
            expanded[at + 7] = d ^ expanded[at - 9];
        }
        let mut keys = Vec::with_capacity(12);
        for i in 0..12 {
            let mut k = [0u8; 4];
            k.copy_from_slice(&expanded[i * 4..i * 4 + 4]);
            keys.push(k);
        }
        Self {
            box_,
            con: V3_CON[word],
            con2: V3_CON2[word],
            order: V3_ORDER[word],
            keys,
        }
    }
    fn add_con(&self, rows: &mut [[u8; 4]; 4], keys: &[[u8; 4]]) {
        for i in 0..4 {
            for j in 0..4 {
                rows[i][j] ^= keys[i][self.con2[j]];
            }
        }
    }
    fn add(&self, rows: &mut [[u8; 4]; 4], keys: &[[u8; 4]]) {
        for i in 0..4 {
            for j in 0..4 {
                rows[i][j] ^= keys[i][j];
            }
        }
    }
    fn sub(&self, rows: &mut [[u8; 4]; 4]) {
        for i in 0..4 {
            for j in 0..4 {
                rows[i][j] = self.box_[rows[i][j] as usize];
            }
        }
        let before = *rows;
        for i in 0..4 {
            rows[i] = before[self.con2[i]];
        }
    }
    fn shift(&self, rows: &mut [[u8; 4]; 4]) {
        let before = flat(rows);
        for i in 0..16 {
            rows[i / 4][i % 4] = before[self.order[i]];
        }
    }
    fn shift_con(&self, rows: &mut [[u8; 4]; 4]) {
        let old = *rows;
        for i in 0..4 {
            for j in 0..4 {
                rows[i][j] = old[i][self.con2[j]];
            }
        }
    }
    fn block(&self, value: &[u8; 16]) -> [u8; 16] {
        let mut rows = matrix(value);
        self.add_con(&mut rows, &self.keys[0..4]);
        for round in 1..3 {
            self.sub(&mut rows);
            self.shift(&mut rows);
            if round == 1 {
                self.shift_con(&mut rows);
                aes_mix(&mut rows);
            }
            self.add_con(&mut rows, &self.keys[round * 4..round * 4 + 4]);
        }
        self.add(&mut rows, &self.keys[4..8]);
        flat(&rows)
    }
    pub fn encrypt(&self, source: &[u8], iv: &[u8; 16]) -> Vec<u8> {
        assert!(source.len() >= 248, "v3 AesV3 source too short");
        let mut plaintext = [0u8; 32];
        for i in 0..31 {
            let at = i * 8;
            let n0 = (source[at] >> 4) & 2;
            let n1 = n0 | (source[at + 1] & 64);
            let n2 = n1 | ((source[at + 2] >> 2) & 1);
            let n3 = n2 | ((source[at + 3] << 3) & 128);
            let n4 = n3 | ((source[at + 4] >> 1) & 4);
            let n5 = n4 | ((source[at + 5] << 3) & 16);
            let n6 = n5 | ((source[at + 6] << 5) & 32);
            plaintext[i] = n6 | ((source[at + 7] >> 4) & 8);
        }
        plaintext[31] = 1;
        let mut key = Vec::with_capacity(32);
        let mut previous = *iv;
        for i in 0..2 {
            let mut block_in = [0u8; 16];
            for j in 0..16 {
                block_in[j] = plaintext[i * 16 + j] ^ previous[j];
            }
            let value = self.block(&block_in);
            key.extend_from_slice(&value);
            previous = value;
        }
        let mut out = source.to_vec();
        for i in 0..31 {
            let at = i * 8;
            let k = key[i];
            out[at] &= 0xdf;
            out[at] |= (k << 4) & 32;
            out[at + 1] &= 0xbf;
            out[at + 1] |= k & 64;
            out[at + 2] &= 0xfb;
            out[at + 2] |= (k << 2) & 4;
            out[at + 3] &= 0xef;
            out[at + 3] |= (k >> 3) & 16;
            out[at + 4] &= 0xf7;
            out[at + 4] |= (k.wrapping_shl(1)) & 8;
            out[at + 5] &= 0xfd;
            out[at + 5] |= (k >> 3) & 2;
            out[at + 6] &= 0xfe;
            out[at + 6] |= (k >> 5) & 1;
            out[at + 7] &= 0x7f;
            out[at + 7] |= (k << 4) & 128;
        }
        let mut result = Vec::with_capacity(out.len() + 1);
        result.push(*key.last().unwrap());
        result.extend_from_slice(&out);
        result
    }
}

const V5_CON: [[usize; 4]; 4] = [[2, 0, 3, 1], [1, 3, 2, 0], [3, 2, 1, 0], [2, 3, 1, 0]];
const V5_ORDER: [[usize; 16]; 4] = [
    [0, 9, 14, 15, 4, 13, 2, 7, 8, 1, 6, 3, 12, 5, 10, 11],
    [0, 9, 14, 11, 4, 13, 2, 3, 8, 1, 6, 15, 12, 5, 10, 7],
    [0, 9, 14, 3, 4, 13, 2, 15, 8, 1, 6, 11, 12, 5, 10, 7],
    [0, 9, 14, 15, 4, 13, 2, 3, 8, 1, 6, 11, 12, 5, 10, 7],
];
const V5_INIT: [u32; 4] = [0xbbb5de72, 0xd4638d5b, 0x92a5f73b, 0x89f8a1c9];

pub struct AesV3V5 {
    box_: &'static [u8],
    con: [usize; 4],
    order: [usize; 16],
    keys: Vec<[u8; 4]>,
}

impl AesV3V5 {
    pub fn new(key: &[u8; 16], khronos: u32) -> Self {
        let word = (khronos & 3) as usize;
        let box_ = &v5_sbox()[word * 256..(word + 1) * 256];
        let init = V5_INIT[word];
        let mut initial = [0u8; 16];
        for i in 0..4 {
            initial[i * 4..i * 4 + 4].copy_from_slice(&init.to_le_bytes());
        }
        let mut expanded = vec![0u8; 48];
        let mixed = xor_bytes(&initial, key);
        expanded[..16].copy_from_slice(&mixed);
        let mut rounds = 8u32;
        for i in 4..12usize {
            let at = 4 * (i - 1);
            let mut a = expanded[at];
            let mut b = expanded[at + 1];
            let mut c = expanded[at + 2];
            let mut d = expanded[at + 3];
            if i & 3 == 0 {
                let t = ((init.wrapping_shr(rounds & 24) ^ box_[b as usize] as u32) & 255) as u8;
                let old_a = a;
                a = t;
                b = box_[c as usize];
                c = box_[d as usize];
                d = box_[old_a as usize];
            }
            rounds = rounds.wrapping_add(2);
            expanded[at + 4] = a ^ expanded[at - 12];
            expanded[at + 5] = b ^ expanded[at - 11];
            expanded[at + 6] = c ^ expanded[at - 10];
            expanded[at + 7] = d ^ expanded[at - 9];
        }
        let mut keys = Vec::with_capacity(12);
        for i in 0..12 {
            let mut k = [0u8; 4];
            k.copy_from_slice(&expanded[i * 4..i * 4 + 4]);
            keys.push(k);
        }
        Self {
            box_,
            con: V5_CON[word],
            order: V5_ORDER[word],
            keys,
        }
    }
    fn add_con(&self, rows: &mut [[u8; 4]; 4], keys: &[[u8; 4]]) {
        for i in 0..4 {
            for j in 0..4 {
                rows[i][j] ^= keys[i][self.con[j]];
            }
        }
    }
    fn add(&self, rows: &mut [[u8; 4]; 4], keys: &[[u8; 4]]) {
        for i in 0..4 {
            for j in 0..4 {
                rows[i][j] ^= keys[i][j];
            }
        }
    }
    fn sub(&self, rows: &mut [[u8; 4]; 4]) {
        for i in 0..4 {
            for j in 0..4 {
                rows[i][j] = self.box_[rows[i][j] as usize];
            }
        }
        let before = *rows;
        for i in 0..4 {
            rows[i] = before[self.con[i]];
        }
    }
    fn shift(&self, rows: &mut [[u8; 4]; 4]) {
        let before = flat(rows);
        for i in 0..16 {
            rows[i / 4][i % 4] = before[self.order[i]];
        }
    }
    fn shift_con(&self, rows: &mut [[u8; 4]; 4]) {
        let old = *rows;
        for i in 0..4 {
            for j in 0..4 {
                rows[i][j] = old[i][self.con[j]];
            }
        }
    }
    fn block(&self, value: &[u8; 16]) -> [u8; 16] {
        let mut rows = matrix(value);
        self.add_con(&mut rows, &self.keys[0..4]);
        for round in 1..3 {
            self.sub(&mut rows);
            self.shift(&mut rows);
            if round == 1 {
                self.shift_con(&mut rows);
                aes_mix(&mut rows);
            }
            self.add_con(&mut rows, &self.keys[round * 4..round * 4 + 4]);
        }
        self.add(&mut rows, &self.keys[4..8]);
        flat(&rows)
    }
    pub fn encrypt(&self, source: &[u8], iv: &[u8; 16]) -> Vec<u8> {
        assert!(source.len() >= 248, "v5 AesV3 source too short");
        const WIRE: [usize; 8] = [6, 5, 3, 4, 2, 7, 1, 0];
        const COMPACT: [usize; 8] = [1, 7, 3, 6, 2, 0, 4, 5];
        let mut plaintext = [0u8; 32];
        for i in 0..31 {
            for j in 0..8 {
                plaintext[i] |= (((source[i * 8 + j] >> WIRE[j]) & 1) << COMPACT[j]) as u8;
            }
        }
        plaintext[31] = 1;
        let mut first_in = [0u8; 16];
        for j in 0..16 {
            first_in[j] = plaintext[j] ^ iv[j];
        }
        let first = self.block(&first_in);
        let mut second_in = [0u8; 16];
        for j in 0..16 {
            second_in[j] = plaintext[16 + j] ^ first[j];
        }
        let second = self.block(&second_in);
        let mut key = [0u8; 32];
        key[..16].copy_from_slice(&first);
        key[16..].copy_from_slice(&second);
        let mut out = source.to_vec();
        for i in 0..31 {
            for j in 0..8 {
                let at = i * 8 + j;
                let bit = ((key[i] >> COMPACT[j]) & 1) << WIRE[j];
                out[at] = (out[at] & !(1 << WIRE[j])) | bit;
            }
        }
        let mut result = Vec::with_capacity(out.len() + 1);
        result.push(key[31]);
        result.extend_from_slice(&out);
        result
    }
}

pub fn key_hash(sign_key: &[u8], random: u32) -> ([u8; 32], [u8; 4]) {
    let mut input = Vec::with_capacity(sign_key.len() * 2 + 4);
    input.extend_from_slice(sign_key);
    input.extend_from_slice(&random.to_le_bytes());
    input.extend_from_slice(sign_key);
    let hash = sm3(&input);
    let d1 = (random >> 16) & 255;
    let d2 = ((d1 << 11) | (random >> 24)) ^ (d1 >> 5) ^ d1;
    (hash, (!d2).to_le_bytes())
}

pub fn xmxor(data: &[u8], key: &[u8]) -> Vec<u8> {
    let mut encoded = vec![0u8; data.len()];
    for i in 0..data.len() {
        let at = (i * 4) & 28;
        let d0 = key[at];
        let d1 = key[at + 1];
        let mut d2 = ((data[i] << 4) | (data[i] >> 4)).wrapping_add(d0);
        d2 = (!d2) ^ d1;
        d2 = (d2 << 3) | (d2 >> 5);
        d2 = d2.wrapping_add(d1);
        d2 ^= d0;
        encoded[data.len() - i - 1] = !d2;
    }
    if encoded.len() < 4 {
        return encoded;
    }
    let last = encoded[encoded.len() - 1] ^ encoded[encoded.len() - 2];
    let first = encoded[0];
    encoded[0] = (!last).wrapping_add(first);
    encoded[1] = (encoded[0] ^ encoded[encoded.len() - 1] ^ 254).wrapping_add(encoded[1]);
    encoded[2] = encoded[2]
        .wrapping_add((last.wrapping_sub(first)) ^ ((encoded[1] << 3) | (encoded[1] >> 5)) ^ 2);
    for i in 0..encoded.len() - 4 {
        let temp =
            ((encoded[i + 2] << 3) | (encoded[i + 2] >> 5)) ^ encoded[i + 1] ^ ((i + 3) as u8);
        encoded[i + 3] = (!temp).wrapping_add(encoded[i + 3]);
    }
    let len = encoded.len();
    encoded[len - 1] ^= encoded[len - 2];
    let mut sum = 0u8;
    for i in 0..len - 1 {
        sum = sum.wrapping_add(encoded[i + 1]);
    }
    encoded[0] = (encoded[0] ^ encoded[1]).wrapping_add(sum);
    encoded
}

pub fn md5_key_hash(sign_key: &[u8; 32], random: u32) -> ([u8; 32], [u8; 4]) {
    key_hash(sign_key, random)
}

pub fn _md5(data: &[u8]) -> [u8; 16] {
    md5(data)
}
