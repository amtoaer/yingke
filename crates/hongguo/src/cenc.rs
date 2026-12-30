//! CENC-AES-CTR MP4 parsing, decryption and container rewriting.
//! Ported from hongguo.js/rangeMedia.js (GPL-3.0-only).
//! SPDX-License-Identifier: GPL-3.0-only
use std::collections::HashMap;

use aes::cipher::{KeyIvInit, StreamCipher};
use ctr::Ctr128BE;
use reqwest::{Client, header};

use crate::{Error, Result};

type Aes128Ctr = Ctr128BE<::aes::Aes128>;

const MAX_FILE: u64 = 1024 * 1024 * 1024;
const MAX_MOOV: usize = 4 * 1024 * 1024;
const MAX_SAMPLES: usize = 100_000;

#[derive(Clone, Debug)]
pub struct Mp4Box {
    pub typ: [u8; 4],
    pub off: usize,
    pub size: usize,
    pub hdr: usize,
    pub children: Option<Vec<Mp4Box>>,
}

#[derive(Clone, Debug)]
pub struct RemoteBox {
    pub typ: [u8; 4],
    pub off: u64,
    pub size: u64,
}

#[derive(Clone, Debug)]
pub struct Track {
    pub sizes: Vec<u64>,
    pub offs: Vec<u64>,
    pub ivs: Vec<[u8; 8]>,
    pub encrypted: bool,
}

#[derive(Clone, Debug)]
pub struct Segment {
    pub start: u64,
    pub size: u64,
    pub buffer: Option<Vec<u8>>,
    pub remote: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct Sample {
    pub offset: u64,
    pub size: u64,
    pub iv: [u8; 8],
}

#[derive(Debug)]
pub struct CencPlan {
    pub size: u64,
    pub segments: Vec<Segment>,
    pub samples: Vec<Sample>,
    pub encrypted: bool,
}

fn rd16(data: &[u8], at: usize) -> Result<u16> {
    data.get(at..at + 2)
        .map(|b| u16::from_be_bytes(b.try_into().unwrap()))
        .ok_or(Error::Shape)
}

fn rd32(data: &[u8], at: usize) -> Result<u32> {
    data.get(at..at + 4)
        .map(|b| u32::from_be_bytes(b.try_into().unwrap()))
        .ok_or(Error::Shape)
}

fn rd64(data: &[u8], at: usize) -> Result<u64> {
    data.get(at..at + 8)
        .map(|b| u64::from_be_bytes(b.try_into().unwrap()))
        .ok_or(Error::Shape)
}

fn typ_of(data: &[u8], at: usize) -> Result<[u8; 4]> {
    data.get(at..at + 4)
        .map(|b| b.try_into().unwrap())
        .ok_or(Error::Shape)
}

fn is(types: &[[u8; 4]], typ: &[u8; 4]) -> bool {
    types.iter().any(|t| t == typ)
}

pub fn parse_boxes(data: &[u8], start: usize, end: usize, depth: usize) -> Result<Vec<Mp4Box>> {
    if depth > 32 {
        return Err(Error::Shape);
    }
    let mut boxes = Vec::new();
    let mut off = start;
    while off + 8 <= end {
        let mut size = rd32(data, off)? as usize;
        let typ = typ_of(data, off + 4)?;
        let mut hdr = 8usize;
        if size == 1 {
            if off + 16 > end {
                return Err(Error::Shape);
            }
            size = usize::try_from(rd64(data, off + 8)?).map_err(|_| Error::Shape)?;
            hdr = 16;
        } else if size == 0 {
            size = end - off;
        }
        if size < hdr || off.checked_add(size).is_none_or(|v| v > end) {
            return Err(Error::Shape);
        }
        let container = [
            *b"moov", *b"trak", *b"mdia", *b"minf", *b"stbl", *b"edts", *b"dinf", *b"udta",
        ];
        let children = if is(&container, &typ) {
            Some(parse_boxes(data, off + hdr, off + size, depth + 1)?)
        } else {
            None
        };
        boxes.push(Mp4Box {
            typ,
            off,
            size,
            hdr,
            children,
        });
        off += size;
    }
    if off != end {
        return Err(Error::Shape);
    }
    Ok(boxes)
}

fn walk_boxes<'a>(boxes: &'a [Mp4Box], out: &mut Vec<&'a Mp4Box>) {
    for b in boxes {
        if let Some(children) = &b.children {
            walk_boxes(children, out);
        }
        out.push(b);
    }
}

fn find_child<'a>(boxes: Option<&'a [Mp4Box]>, typ: &[u8; 4]) -> Option<&'a Mp4Box> {
    boxes?.iter().find(|b| &b.typ == typ)
}

pub fn has_sample_encryption(boxes: &[Mp4Box]) -> bool {
    boxes
        .iter()
        .any(|b| &b.typ == b"senc" || b.children.as_deref().is_some_and(has_sample_encryption))
}

pub fn mp4_track_info(data: &[u8], top: &[Mp4Box], total: u64) -> Result<Vec<Track>> {
    if top.iter().any(|b| &b.typ == b"moof") {
        return Err(Error::Protected);
    }
    let mut all = Vec::new();
    walk_boxes(top, &mut all);
    let mut tracks = Vec::new();
    let mut sample_budget = 0usize;
    for stbl in all.iter().filter(|b| &b.typ == b"stbl") {
        let stsz = find_child(stbl.children.as_deref(), b"stsz");
        let stco = find_child(stbl.children.as_deref(), b"stco")
            .or_else(|| find_child(stbl.children.as_deref(), b"co64"));
        let stsc = find_child(stbl.children.as_deref(), b"stsc");
        let senc = find_child(stbl.children.as_deref(), b"senc");
        let stsd = find_child(stbl.children.as_deref(), b"stsd");
        let mut encrypted = false;
        if let Some(stsd) = stsd {
            let mut cursor = stsd.off + 16;
            let count = rd32(data, stsd.off + 12)? as usize;
            for _ in 0..count {
                if cursor + 8 > stsd.off + stsd.size {
                    return Err(Error::Shape);
                }
                let size = rd32(data, cursor)? as usize;
                if size < 8 || cursor + size > stsd.off + stsd.size {
                    return Err(Error::Shape);
                }
                let typ = typ_of(data, cursor + 4)?;
                encrypted |= &typ == b"encv" || &typ == b"enca";
                cursor += size;
            }
        }
        if encrypted && (stsz.is_none() || stco.is_none() || stsc.is_none() || senc.is_none()) {
            return Err(Error::Protected);
        }
        let (Some(stsz), Some(stco), Some(stsc)) = (stsz, stco, stsc) else {
            continue;
        };
        let ss = rd32(data, stsz.off + 12)?;
        let n = rd32(data, stsz.off + 16)? as usize;
        sample_budget += n;
        if sample_budget > MAX_SAMPLES || n > MAX_SAMPLES {
            return Err(Error::Limit);
        }
        if ss == 0 && 20 + n * 4 > stsz.size {
            return Err(Error::Shape);
        }
        let mut sizes = Vec::with_capacity(n);
        if ss == 0 {
            for i in 0..n {
                sizes.push(rd32(data, stsz.off + 20 + i * 4)? as u64);
            }
        } else {
            sizes.resize(n, ss as u64);
        }
        let nc = rd32(data, stco.off + 12)? as usize;
        let chunk_stride = if &stco.typ == b"co64" { 8 } else { 4 };
        if 16 + nc * chunk_stride > stco.size {
            return Err(Error::Shape);
        }
        let mut chunk_offs = Vec::with_capacity(nc);
        for i in 0..nc {
            let pos = stco.off + 16 + i * chunk_stride;
            let offset = if chunk_stride == 8 {
                rd64(data, pos)?
            } else {
                rd32(data, pos)? as u64
            };
            chunk_offs.push(offset);
        }
        let ns = rd32(data, stsc.off + 12)? as usize;
        if 16 + ns * 12 > stsc.size {
            return Err(Error::Shape);
        }
        let mut stsc_tab = Vec::with_capacity(ns);
        for i in 0..ns {
            stsc_tab.push((
                rd32(data, stsc.off + 16 + i * 12)?,
                rd32(data, stsc.off + 20 + i * 12)?,
                rd32(data, stsc.off + 24 + i * 12)?,
            ));
        }
        let mut ivs = Vec::new();
        if let Some(senc) = senc {
            let sc = rd32(data, senc.off + 12)? as usize;
            if rd32(data, senc.off + 8)? != 0 || sc != n || senc.size != 16 + sc * 8 {
                return Err(Error::Protected);
            }
            for i in 0..sc {
                let iv: [u8; 8] = data
                    .get(senc.off + 16 + i * 8..senc.off + 24 + i * 8)
                    .ok_or(Error::Shape)?
                    .try_into()
                    .unwrap();
                ivs.push(iv);
            }
        }
        if senc.is_none()
            && stbl
                .children
                .as_deref()
                .is_some_and(|c| c.iter().any(|b| &b.typ == b"saio" || &b.typ == b"saiz"))
        {
            return Err(Error::Protected);
        }
        if n > 0 && (stsc_tab.is_empty() || stsc_tab[0].0 != 1) {
            return Err(Error::Shape);
        }
        for (i, (first, samples, _)) in stsc_tab.iter().enumerate() {
            if *first < 1
                || *first as usize > nc
                || *samples < 1
                || *samples as usize > n
                || (i > 0 && *first <= stsc_tab[i - 1].0)
            {
                return Err(Error::Shape);
            }
        }
        let mut chunk_spc = vec![1u32; nc];
        for (i, (first, samples, _)) in stsc_tab.iter().enumerate() {
            let next = stsc_tab
                .get(i + 1)
                .map(|(f, _, _)| *f as usize)
                .unwrap_or(nc + 1);
            for ci in (*first as usize - 1)..(next - 1) {
                if let Some(slot) = chunk_spc.get_mut(ci) {
                    *slot = *samples;
                }
            }
        }
        let mut sample_offs = Vec::with_capacity(n);
        let mut si = 0usize;
        for ci in 0..nc {
            let mut off = chunk_offs[ci];
            let spc = chunk_spc[ci].max(1) as usize;
            for _ in 0..spc {
                if si >= n {
                    break;
                }
                sample_offs.push(off);
                off += sizes[si];
                si += 1;
            }
        }
        if si != n {
            return Err(Error::Shape);
        }
        if sample_offs
            .iter()
            .zip(sizes.iter())
            .any(|(off, size)| off.saturating_add(*size) > total)
        {
            return Err(Error::Shape);
        }
        tracks.push(Track {
            sizes,
            offs: sample_offs,
            ivs,
            encrypted,
        });
    }
    Ok(tracks)
}

fn decrypt_sample(key: &[u8; 16], nonce: &[u8; 8], ciphertext: &[u8]) -> Vec<u8> {
    let mut iv = [0u8; 16];
    iv[..8].copy_from_slice(nonce);
    let mut stream = Aes128Ctr::new_from_slices(key, &iv).expect("aes ctr");
    let mut out = ciphertext.to_vec();
    stream.apply_keystream(&mut out);
    out
}

pub fn decrypt_sample_range(
    key: &[u8; 16],
    nonce: &[u8; 8],
    within_sample: u64,
    ciphertext: &[u8],
) -> Vec<u8> {
    let mut iv = [0u8; 16];
    iv[..8].copy_from_slice(nonce);
    iv[8..].copy_from_slice(&(within_sample / 16).to_be_bytes());
    let mut stream = Aes128Ctr::new_from_slices(key, &iv).expect("aes ctr");
    let remainder = (within_sample % 16) as usize;
    if remainder > 0 {
        let mut discard = vec![0u8; remainder];
        stream.apply_keystream(&mut discard);
    }
    let mut out = ciphertext.to_vec();
    stream.apply_keystream(&mut out);
    out
}

fn clone_tree(b: &Mp4Box) -> Mp4Box {
    Mp4Box {
        typ: b.typ,
        off: b.off,
        size: b.size,
        hdr: b.hdr,
        children: b
            .children
            .as_ref()
            .map(|c| c.iter().map(clone_tree).collect()),
    }
}

fn prune(b: &mut Mp4Box) {
    let Some(children) = &mut b.children else {
        return;
    };
    children.retain(|c| !matches!(&c.typ, b"senc" | b"saio" | b"saiz" | b"sgpd" | b"sbgp"));
    for c in children {
        prune(c);
    }
}

fn rebuild_moov(
    data: &[u8],
    top: &[Mp4Box],
    order: &[RemoteBox],
    relocate: Option<&dyn Fn(u64, usize) -> Result<u64>>,
) -> Result<Vec<u8>> {
    let moov = top.iter().find(|b| &b.typ == b"moov").ok_or(Error::Shape)?;
    let mut tree = clone_tree(moov);
    prune(&mut tree);
    let mut buffer = data.to_vec();
    let mut patches: HashMap<usize, Vec<u8>> = HashMap::new();
    let mut all = Vec::new();
    walk_boxes(std::slice::from_ref(&tree), &mut all);
    for b in all {
        if &b.typ == b"stsd" {
            let content = b.off + 8;
            let count = rd32(data, content + 4)? as usize;
            let mut p = content + 8;
            let mut entries = Vec::new();
            for _ in 0..count {
                let esize = rd32(data, p)? as usize;
                let etyp = typ_of(data, p + 4)?;
                if &etyp == b"encv" || &etyp == b"enca" {
                    let hdr_size = if &etyp == b"encv" { 78 } else { 28 };
                    let children = parse_boxes(data, p + 8 + hdr_size, p + esize, 0)?;
                    let new_type = if &etyp == b"enca" {
                        if rd16(data, p + 16)? != 0 {
                            return Err(Error::Protected);
                        }
                        let sinf = children
                            .iter()
                            .find(|c| &c.typ == b"sinf")
                            .ok_or(Error::Protected)?;
                        let sf = parse_boxes(data, sinf.off + sinf.hdr, sinf.off + sinf.size, 0)?;
                        let frma = sf
                            .iter()
                            .find(|c| &c.typ == b"frma")
                            .ok_or(Error::Protected)?;
                        if frma.size != frma.hdr + 4 {
                            return Err(Error::Protected);
                        }
                        typ_of(data, frma.off + frma.hdr)?
                    } else {
                        let sinf = children.iter().find(|c| &c.typ == b"sinf");
                        let mut original = None;
                        if let Some(sinf) = sinf {
                            let sf =
                                parse_boxes(data, sinf.off + sinf.hdr, sinf.off + sinf.size, 0)?;
                            if let Some(frma) = sf.iter().find(|c| &c.typ == b"frma")
                                && frma.size == frma.hdr + 4
                            {
                                original = Some(typ_of(data, frma.off + frma.hdr)?);
                            }
                        }
                        let avc = children.iter().any(|c| &c.typ == b"avcC");
                        let hevc = children.iter().any(|c| &c.typ == b"hvcC");
                        let new_type = original.unwrap_or(if avc && !hevc {
                            *b"avc1"
                        } else if hevc && !avc {
                            *b"hvc1"
                        } else {
                            return Err(Error::Protected);
                        });
                        let allowed = [*b"avc1", *b"avc3", *b"hvc1", *b"hev1"];
                        if !is(&allowed, &new_type)
                            || (new_type.starts_with(b"avc") && (!avc || hevc))
                            || (new_type.starts_with(b"hvc") && (avc || !hevc))
                        {
                            return Err(Error::Protected);
                        }
                        new_type
                    };
                    let allowed_audio = [*b"mp4a", *b"ac-3", *b"ec-3", *b"Opus", *b"fLaC"];
                    if &etyp == b"enca" && !is(&allowed_audio, &new_type) {
                        return Err(Error::Protected);
                    }
                    let mut entry = vec![0u8; 8 + hdr_size];
                    entry[4..8].copy_from_slice(&new_type);
                    entry[8..].copy_from_slice(&data[p + 8..p + 8 + hdr_size]);
                    for child in &children {
                        if &child.typ != b"sinf" {
                            entry.extend_from_slice(&data[child.off..child.off + child.size]);
                        }
                    }
                    let len = entry.len() as u32;
                    entry[..4].copy_from_slice(&len.to_be_bytes());
                    entries.push(entry);
                } else {
                    entries.push(data[p..p + esize].to_vec());
                }
                p += esize;
            }
            let mut stsd_hdr = data[b.off..content + 8].to_vec();
            if stsd_hdr.len() < 16 {
                return Err(Error::Shape);
            }
            stsd_hdr[12..16].copy_from_slice(&(entries.len() as u32).to_be_bytes());
            let mut full = stsd_hdr;
            for entry in entries {
                full.extend_from_slice(&entry);
            }
            let len = full.len() as u32;
            full[..4].copy_from_slice(&len.to_be_bytes());
            patches.insert(b.off, full);
        }
    }
    fn serialize(
        b: &Mp4Box,
        data: &[u8],
        buffer: &[u8],
        patches: &HashMap<usize, Vec<u8>>,
    ) -> Result<Vec<u8>> {
        if let Some(children) = &b.children {
            let mut body = Vec::new();
            for c in children {
                body.extend_from_slice(&serialize(c, data, buffer, patches)?);
            }
            let mut hdr = data[b.off..b.off + b.hdr].to_vec();
            if b.hdr == 8 {
                hdr[..4].copy_from_slice(&((8 + body.len()) as u32).to_be_bytes());
            } else {
                hdr[..4].copy_from_slice(&1u32.to_be_bytes());
                hdr[8..16].copy_from_slice(&((16 + body.len()) as u64).to_be_bytes());
            }
            let mut out = hdr;
            out.extend_from_slice(&body);
            Ok(out)
        } else if let Some(patch) = patches.get(&b.off) {
            Ok(patch.clone())
        } else {
            Ok(buffer[b.off..b.off + b.size].to_vec())
        }
    }
    let first = serialize(&tree, data, &buffer, &patches)?;
    let mut destinations = HashMap::new();
    let mut destination = 0u64;
    for b in order {
        destinations.insert(b.off, destination);
        destination += if &b.typ == b"moov" {
            first.len() as u64
        } else {
            b.size
        };
    }
    let mut leaf_boxes = Vec::new();
    walk_boxes(tree.children.as_deref().unwrap_or(&[]), &mut leaf_boxes);
    if &tree.typ == b"stco" || &tree.typ == b"co64" {
        leaf_boxes.push(&tree);
    }
    for b in leaf_boxes {
        if &b.typ != b"stco" && &b.typ != b"co64" {
            continue;
        }
        let count = rd32(data, b.off + b.hdr + 4)? as usize;
        let stride = if &b.typ == b"co64" { 8 } else { 4 };
        if b.hdr + 8 + count * stride > b.size {
            return Err(Error::Shape);
        }
        for i in 0..count {
            let pos = b.off + b.hdr + 8 + i * stride;
            let old = if stride == 8 {
                rd64(data, pos)?
            } else {
                rd32(data, pos)? as u64
            };
            let updated = if let Some(relocate) = relocate {
                relocate(old, first.len())?
            } else {
                let source = top
                    .iter()
                    .find(|box_| old >= box_.off as u64 && old < (box_.off + box_.size) as u64)
                    .ok_or(Error::Shape)?;
                let dest = *destinations.get(&(source.off as u64)).ok_or(Error::Shape)?;
                old + dest - source.off as u64
            };
            if stride == 8 {
                buffer[pos..pos + 8].copy_from_slice(&updated.to_be_bytes());
            } else {
                let value = u32::try_from(updated).map_err(|_| Error::Shape)?;
                buffer[pos..pos + 4].copy_from_slice(&value.to_be_bytes());
            }
        }
    }
    serialize(&tree, data, &buffer, &patches)
}

pub fn decrypt_mp4_buffer(input: &[u8], key: &[u8; 16]) -> Result<Vec<u8>> {
    let total = input.len();
    let top = parse_boxes(input, 0, total, 0)?;
    let moov = top.iter().find(|b| &b.typ == b"moov").ok_or(Error::Shape)?;
    let tracks = mp4_track_info(input, &top, total as u64)?;
    if (has_sample_encryption(&top) || tracks.iter().any(|t| t.encrypted || !t.ivs.is_empty()))
        && key.iter().all(|b| *b == 0)
    {
        return Err(Error::Protected);
    }
    let mut data = input.to_vec();
    for track in &tracks {
        for (i, off) in track.offs.iter().enumerate() {
            let size = track.sizes[i] as usize;
            let off = *off as usize;
            if off + size > total {
                return Err(Error::Shape);
            }
            if let Some(iv) = track.ivs.get(i) {
                let plain = decrypt_sample(key, iv, &data[off..off + size]);
                data[off..off + size].copy_from_slice(&plain);
            }
        }
    }
    let mut order = top.clone();
    let first_media = order.iter().position(|b| &b.typ == b"mdat");
    if let Some(first_media) = first_media
        && let Some(moov_pos) = order.iter().position(|b| &b.typ == b"moov")
        && moov_pos > first_media
    {
        let moov = order.remove(moov_pos);
        order.insert(first_media, moov);
    }
    let remote_order: Vec<RemoteBox> = order
        .iter()
        .map(|b| RemoteBox {
            typ: b.typ,
            off: b.off as u64,
            size: b.size as u64,
        })
        .collect();
    let new_moov = rebuild_moov(&data, &top, &remote_order, None)?;
    let mut out = Vec::new();
    for b in &order {
        if &b.typ == b"moov" {
            out.extend_from_slice(&new_moov);
        } else {
            out.extend_from_slice(&data[b.off..b.off + b.size]);
        }
    }
    let _ = moov;
    Ok(out)
}

pub fn assert_unencrypted_mp4(data: &[u8]) -> Result<()> {
    let boxes = parse_boxes(data, 0, data.len(), 0)?;
    if !boxes.iter().any(|b| &b.typ == b"moov") || !boxes.iter().any(|b| &b.typ == b"mdat") {
        return Err(Error::Shape);
    }
    if has_sample_encryption(&boxes)
        || mp4_track_info(data, &boxes, data.len() as u64)?
            .iter()
            .any(|t| t.encrypted || !t.ivs.is_empty())
    {
        return Err(Error::Protected);
    }
    Ok(())
}

pub fn plan_from_metadata(metadata: &[u8], boxes: &[RemoteBox], total: u64) -> Result<CencPlan> {
    if boxes.iter().any(|b| &b.typ == b"moof") {
        return Err(Error::Protected);
    }
    let local_boxes = parse_boxes(metadata, 0, metadata.len(), 0)?;
    let moov = boxes
        .iter()
        .find(|b| &b.typ == b"moov")
        .ok_or(Error::Shape)?;
    let mut order: Vec<RemoteBox> = boxes
        .iter()
        .filter(|b| b.off != moov.off)
        .cloned()
        .collect();
    let first_media = order
        .iter()
        .position(|b| &b.typ == b"mdat")
        .ok_or(Error::Shape)?;
    order.insert(first_media, moov.clone());
    let tracks = mp4_track_info(metadata, &local_boxes, total)?;
    let relocate = |offset: u64, moov_size: usize| -> Result<u64> {
        let mut destination = 0u64;
        for b in &order {
            if &b.typ != b"moov" && offset >= b.off && offset < b.off + b.size {
                return Ok(destination + offset - b.off);
            }
            destination += if &b.typ == b"moov" {
                moov_size as u64
            } else {
                b.size
            };
        }
        Err(Error::Shape)
    };
    let rebuilt = rebuild_moov(
        metadata,
        &local_boxes,
        &local_boxes_remote(&local_boxes),
        Some(&relocate),
    )?;
    let mut size = 0u64;
    let mut segments = Vec::new();
    for b in &order {
        let (seg_size, buffer, remote) = if &b.typ == b"moov" {
            (rebuilt.len() as u64, Some(rebuilt.clone()), None)
        } else {
            (b.size, None, Some(b.off))
        };
        segments.push(Segment {
            start: size,
            size: seg_size,
            buffer,
            remote,
        });
        size += seg_size;
    }
    let mut samples: Vec<Sample> = tracks
        .iter()
        .flat_map(|track| {
            track.ivs.iter().enumerate().filter_map(move |(i, iv)| {
                Some(Sample {
                    offset: *track.offs.get(i)?,
                    size: *track.sizes.get(i)?,
                    iv: *iv,
                })
            })
        })
        .collect();
    samples.sort_by_key(|s| s.offset);
    if samples.len() > MAX_SAMPLES {
        return Err(Error::Limit);
    }
    for sample in &samples {
        if sample.offset.saturating_add(sample.size) > total {
            return Err(Error::Shape);
        }
    }
    let encrypted = has_sample_encryption(&local_boxes)
        || tracks.iter().any(|t| t.encrypted || !t.ivs.is_empty());
    Ok(CencPlan {
        size,
        segments,
        samples,
        encrypted,
    })
}

fn local_boxes_remote(boxes: &[Mp4Box]) -> Vec<RemoteBox> {
    boxes
        .iter()
        .map(|b| RemoteBox {
            typ: b.typ,
            off: b.off as u64,
            size: b.size as u64,
        })
        .collect()
}

async fn fetch_range(
    client: &Client,
    url: &str,
    user_agent: &str,
    start: u64,
    end: u64,
) -> Result<(Vec<u8>, String)> {
    let response = crate::media::get_range(client, url, user_agent, start, end).await?;
    let status = response.status().as_u16();
    if status != 206 && status != 200 {
        return Err(Error::Status(status));
    }
    let range = response
        .headers()
        .get(header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .unwrap_or_default();
    let expected = (end - start + 1) as usize;
    let mut body = Vec::new();
    let mut response = response;
    while let Some(chunk) = response.chunk().await.map_err(crate::net)? {
        if body.len() + chunk.len() > expected {
            return Err(Error::Limit);
        }
        body.extend_from_slice(&chunk);
    }
    if status == 206 {
        let (actual_start, actual_end, _) = parse_content_range(&range).ok_or(Error::Shape)?;
        if actual_start != start
            || actual_end < start
            || body.len() != (actual_end - start + 1) as usize
        {
            return Err(Error::Shape);
        }
    }
    Ok((body, range))
}

fn parse_content_range(value: &str) -> Option<(u64, u64, u64)> {
    let value = value.strip_prefix("bytes ")?;
    let (range, total) = value.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    Some((start.parse().ok()?, end.parse().ok()?, total.parse().ok()?))
}

pub async fn probe(client: &Client, url: &str, user_agent: &str) -> Result<CencPlan> {
    let (prefix, range) = fetch_range(client, url, user_agent, 0, 65535).await?;
    let (_, probe_end, total) = parse_content_range(&range).ok_or(Error::Shape)?;
    if !(8..=MAX_FILE).contains(&total) {
        return Err(Error::Shape);
    }
    if probe_end != (total - 1).min(65535) {
        return Err(Error::Shape);
    }
    let mut boxes = Vec::new();
    let mut metadata: Option<Vec<u8>> = None;
    let mut offset = 0u64;
    while offset < total {
        if boxes.len() >= 128 {
            return Err(Error::Limit);
        }
        let end = (offset + 15).min(total - 1);
        let (header, _) = fetch_range(client, url, user_agent, offset, end).await?;
        if header.len() < 8 {
            return Err(Error::Shape);
        }
        let mut size = rd32(&header, 0)? as u64;
        let typ = typ_of(&header, 4)?;
        let mut hdr = 8u64;
        if size == 1 {
            if header.len() < 16 {
                return Err(Error::Shape);
            }
            size = rd64(&header, 8)?;
            hdr = 16;
        } else if size == 0 {
            size = total - offset;
        }
        if size < hdr || offset.checked_add(size).is_none_or(|v| v > total) {
            return Err(Error::Shape);
        }
        boxes.push(RemoteBox {
            typ,
            off: offset,
            size,
        });
        if &typ == b"moov" {
            if metadata.is_some() || size > MAX_MOOV as u64 {
                return Err(Error::Limit);
            }
            let (data, _) = fetch_range(client, url, user_agent, offset, offset + size - 1).await?;
            metadata = Some(data);
        }
        offset += size;
    }
    let metadata = metadata.ok_or(Error::Shape)?;
    let _ = prefix;
    plan_from_metadata(&metadata, &boxes, total)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENC: &str = "0000000866747970000000886d6f6f76000000807472616b000000786d646961000000706d696e66000000687374626c000000187374737a00000000000000000000000100000040000000147374636f0000000000000001000000980000001c7374736300000000000000010000000100000001000000010000001873656e6300000000000000011011121314151617000000486d6461748de7dac3d95eca9fd74f30c1ecf8247a8f25d1b3fd2d11a8a7b458d16a085434381abad4fc22edcfdb743e5361fad8b5d0799d5c9db89392e0fadda310eefde7";
    const PLAIN: &str = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f";

    fn hex(s: &str) -> Vec<u8> {
        crate::sign::hex_decode(s).unwrap()
    }

    #[test]
    fn decrypt_mp4_roundtrip() {
        let enc = hex(ENC);
        let plain = hex(PLAIN);
        let key: [u8; 16] = hex("000102030405060708090a0b0c0d0e0f").try_into().unwrap();
        let out = decrypt_mp4_buffer(&enc, &key).unwrap();
        assert!(out.ends_with(&plain));
        assert!(!out.windows(4).any(|w| w == b"senc"));
        assert!(out.windows(4).any(|w| w == b"moov"));
    }

    #[test]
    fn streaming_plan_matches_whole_file() {
        let enc = hex(ENC);
        let key: [u8; 16] = hex("000102030405060708090a0b0c0d0e0f").try_into().unwrap();
        let top = parse_boxes(&enc, 0, enc.len(), 0).unwrap();
        let moov = top.iter().find(|b| &b.typ == b"moov").unwrap();
        let metadata = &enc[moov.off..moov.off + moov.size];
        let remote: Vec<RemoteBox> = top
            .iter()
            .map(|b| RemoteBox {
                typ: b.typ,
                off: b.off as u64,
                size: b.size as u64,
            })
            .collect();
        let plan = plan_from_metadata(metadata, &remote, enc.len() as u64).unwrap();
        assert!(plan.encrypted);
        assert_eq!(plan.samples.len(), 1);
        assert_eq!(plan.samples[0].size, 64);
        assert!(plan.segments.iter().any(|s| s.buffer.is_some()));
        assert_eq!(plan.segments.iter().map(|s| s.size).sum::<u64>(), plan.size);
        let sample = &plan.samples[0];
        let start = sample.offset as usize;
        let cipher = &enc[start..start + sample.size as usize];
        let plain = decrypt_sample(&key, &sample.iv, cipher);
        assert_eq!(plain, hex(PLAIN));
    }

    #[test]
    fn partial_sample_decryption_matches() {
        let enc = hex(ENC);
        let plain = hex(PLAIN);
        let key: [u8; 16] = hex("000102030405060708090a0b0c0d0e0f").try_into().unwrap();
        let nonce: [u8; 8] = hex("1011121314151617").try_into().unwrap();
        let cipher = &enc[enc.len() - plain.len()..];
        for offset in [0usize, 1, 5, 15, 16, 17, 31, 33] {
            let out = decrypt_sample_range(&key, &nonce, offset as u64, &cipher[offset..]);
            assert_eq!(&out[..], &plain[offset..], "offset {offset}");
            let out =
                decrypt_sample_range(&key, &nonce, offset as u64, &cipher[offset..offset + 1]);
            assert_eq!(&out[..], &plain[offset..offset + 1], "offset {offset}");
        }
    }
}
