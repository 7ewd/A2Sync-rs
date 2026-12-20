//! Standard MIDI File（.mid）と VOCALOID2 の .vsq / VOCALOID 形式の .mid

use super::{RawNote, Sequence, TempoMap};
use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone)]
enum Ev {
    NoteOn { ch: u8, key: u8 },
    NoteOff { ch: u8, key: u8 },
    Meta { kind: u8, data: Vec<u8> },
}

struct Smf {
    division: u32,
    tracks: Vec<Vec<(u64, Ev)>>,
}

fn read_vlq(b: &[u8], pos: &mut usize) -> Result<u32> {
    let mut v: u32 = 0;
    for _ in 0..4 {
        let c = *b.get(*pos).context("MIDI データが途中で終わっています")?;
        *pos += 1;
        v = (v << 7) | (c & 0x7F) as u32;
        if c & 0x80 == 0 {
            return Ok(v);
        }
    }
    Ok(v)
}

fn parse_smf(bytes: &[u8]) -> Result<Smf> {
    if bytes.len() < 14 || &bytes[0..4] != b"MThd" {
        bail!("MIDI ファイルではありません");
    }
    let hlen = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let ntrks = u16::from_be_bytes([bytes[10], bytes[11]]) as usize;
    let div = u16::from_be_bytes([bytes[12], bytes[13]]);
    if div & 0x8000 != 0 {
        bail!("SMPTE 形式の MIDI には対応していません");
    }
    let mut pos = 8 + hlen;
    let mut tracks = Vec::new();
    for _ in 0..ntrks {
        if pos + 8 > bytes.len() {
            break;
        }
        let tag = &bytes[pos..pos + 4];
        let len = u32::from_be_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]]) as usize;
        pos += 8;
        let end = (pos + len).min(bytes.len());
        if tag != b"MTrk" {
            pos = end;
            continue;
        }
        let b = &bytes[pos..end];
        let mut p = 0usize;
        let mut tick: u64 = 0;
        let mut running: u8 = 0;
        let mut evs = Vec::new();
        while p < b.len() {
            tick += read_vlq(b, &mut p)? as u64;
            let mut status = *b.get(p).context("MIDI データが途中で終わっています")?;
            if status & 0x80 != 0 {
                p += 1;
            } else {
                status = running;
            }
            match status {
                0xFF => {
                    let kind = *b.get(p).context("MIDI")?;
                    p += 1;
                    let l = read_vlq(b, &mut p)? as usize;
                    let data = b.get(p..p + l).context("MIDI")?.to_vec();
                    p += l;
                    evs.push((tick, Ev::Meta { kind, data }));
                }
                0xF0 | 0xF7 => {
                    let l = read_vlq(b, &mut p)? as usize;
                    p += l;
                }
                s => {
                    running = s;
                    let ch = s & 0x0F;
                    let d1 = *b.get(p).unwrap_or(&0);
                    let two = !matches!(s & 0xF0, 0xC0 | 0xD0);
                    let d2 = if two { *b.get(p + 1).unwrap_or(&0) } else { 0 };
                    p += if two { 2 } else { 1 };
                    match s & 0xF0 {
                        0x90 if d2 > 0 => evs.push((tick, Ev::NoteOn { ch, key: d1 })),
                        0x90 | 0x80 => evs.push((tick, Ev::NoteOff { ch, key: d1 })),
                        _ => {}
                    }
                }
            }
        }
        tracks.push(evs);
        pos = end;
    }
    Ok(Smf { division: div as u32, tracks })
}

fn decode_text(b: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(b) {
        return s.to_string();
    }
    encoding_rs::SHIFT_JIS.decode(b).0.into_owned()
}

fn tempo_map(smf: &Smf) -> TempoMap {
    let mut tempos = Vec::new();
    for t in &smf.tracks {
        for (tick, e) in t {
            if let Ev::Meta { kind: 0x51, data } = e {
                if data.len() >= 3 {
                    let us = ((data[0] as u32) << 16) | ((data[1] as u32) << 8) | data[2] as u32;
                    if us > 0 {
                        tempos.push((*tick as f64, 60_000_000.0 / us as f64));
                    }
                }
            }
        }
    }
    TempoMap::new(smf.division as f64, tempos)
}

fn track_name(t: &[(u64, Ev)]) -> String {
    t.iter()
        .find_map(|(_, e)| match e {
            Ev::Meta { kind: 0x03, data } => Some(decode_text(data)),
            _ => None,
        })
        .unwrap_or_default()
}

/// VSQ 形式（テキストイベントに "DM:0000:" 付きの INI が入っている）か
fn vsq_texts(smf: &Smf) -> Vec<String> {
    smf.tracks
        .iter()
        .skip(1)
        .map(|t| {
            let mut acc = String::new();
            for (_, e) in t {
                if let Ev::Meta { kind: 0x01, data } = e {
                    let s = encoding_rs::SHIFT_JIS.decode(data).0.into_owned();
                    // "DM:0000:" を取り除く
                    let rest: String = s.chars().skip(3).collect();
                    let rest = match rest.find(':') {
                        Some(i) => rest[i + 1..].to_string(),
                        None => rest,
                    };
                    acc.push_str(&rest);
                }
            }
            acc
        })
        .filter(|s| !s.is_empty())
        .collect()
}

fn parse_ini(text: &str) -> HashMap<String, Vec<(String, String)>> {
    let mut map: HashMap<String, Vec<(String, String)>> = HashMap::new();
    let mut cur = String::new();
    for line in text.lines().map(|l| l.trim()).filter(|l| !l.is_empty()) {
        if line.starts_with('[') && line.ends_with(']') {
            cur = line[1..line.len() - 1].to_string();
            map.entry(cur.clone()).or_default();
        } else if let Some((k, v)) = line.split_once('=') {
            map.entry(cur.clone()).or_default().push((k.to_string(), v.to_string()));
        }
    }
    map
}

fn read_vsq_like(smf: &Smf, texts: &[String], track: usize) -> Result<Sequence> {
    let tm = tempo_map(smf);
    let idx = track.saturating_sub(1);
    let text = texts.get(idx).with_context(|| format!("トラック {track} が存在しません（全 {} トラック）", texts.len()))?;
    let first = parse_ini(&texts[0]);
    let pre_measure: f64 = first
        .values()
        .flatten()
        .find(|(k, _)| k == "PreMeasure")
        .and_then(|(_, v)| v.trim().parse().ok())
        .unwrap_or(0.0);
    // 先頭の拍子
    let (mut nu, mut de) = (4.0, 4.0);
    for (_, e) in smf.tracks.first().map(|t| t.as_slice()).unwrap_or(&[]) {
        if let Ev::Meta { kind: 0x58, data } = e {
            if data.len() >= 2 {
                nu = data[0] as f64;
                de = 2f64.powi(data[1] as i32);
                break;
            }
        }
    }
    let prefix_ticks = pre_measure * smf.division as f64 * 4.0 * nu / de;
    let offset = tm.tick_to_sec(prefix_ticks);
    let ini = parse_ini(text);
    let mut notes = Vec::new();
    for (tick, id) in ini.get("EventList").cloned().unwrap_or_default() {
        let Ok(tick) = tick.trim().parse::<f64>() else { continue };
        let Some(sec) = ini.get(id.trim()) else { continue };
        let get = |k: &str| sec.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone());
        if get("Type").as_deref() != Some("Anote") {
            continue;
        }
        let len: f64 = get("Length").and_then(|v| v.parse().ok()).unwrap_or(0.0);
        let key: f64 = get("Note#").and_then(|v| v.parse().ok()).unwrap_or(60.0);
        let lyric = get("LyricHandle")
            .and_then(|h| ini.get(h.trim()).and_then(|s| s.iter().find(|(k, _)| k == "L0").map(|(_, v)| v.clone())))
            .map(|l0| l0.split(',').next().unwrap_or("").trim_matches('"').to_string())
            .unwrap_or_else(|| "あ".into());
        notes.push(RawNote {
            start_s: tm.tick_to_sec(tick) - offset,
            end_s: tm.tick_to_sec(tick + len) - offset,
            pitch: key,
            lyric,
        });
    }
    let names = texts
        .iter()
        .map(|t| {
            parse_ini(t)
                .get("Common")
                .and_then(|c| c.iter().find(|(k, _)| k == "Name").map(|(_, v)| v.clone()))
                .unwrap_or_default()
        })
        .collect();
    Ok(Sequence { notes, track_count: texts.len(), track_names: names })
}

fn read_standard(smf: &Smf, track: usize) -> Result<Sequence> {
    let tm = tempo_map(smf);
    // ノートを持つトラックだけを対象にする
    let note_tracks: Vec<&Vec<(u64, Ev)>> = smf.tracks.iter().filter(|t| t.iter().any(|(_, e)| matches!(e, Ev::NoteOn { .. }))).collect();
    if note_tracks.is_empty() {
        bail!("ノートの入ったトラックがありません");
    }
    let t = *note_tracks
        .get(track.saturating_sub(1))
        .with_context(|| format!("トラック {track} が存在しません（ノートのあるトラックは {} 個）", note_tracks.len()))?;
    // 歌詞イベント（無ければテキストイベント）
    let lyric_kind = if t.iter().any(|(_, e)| matches!(e, Ev::Meta { kind: 0x05, .. })) { 0x05 } else { 0x01 };
    let mut lyrics: Vec<(u64, String)> = t
        .iter()
        .filter_map(|(tick, e)| match e {
            Ev::Meta { kind, data } if *kind == lyric_kind => Some((*tick, decode_text(data).trim().to_string())),
            _ => None,
        })
        .filter(|(_, s)| !s.is_empty())
        .collect();
    lyrics.sort_by_key(|l| l.0);
    let has_lyrics = !lyrics.is_empty();
    let mut open: HashMap<(u8, u8), u64> = HashMap::new();
    let mut raw: Vec<(u64, u64, u8)> = Vec::new();
    for (tick, e) in t {
        match e {
            Ev::NoteOn { ch, key } => {
                if let Some(s) = open.remove(&(*ch, *key)) {
                    raw.push((s, *tick, *key));
                }
                open.insert((*ch, *key), *tick);
            }
            Ev::NoteOff { ch, key } => {
                if let Some(s) = open.remove(&(*ch, *key)) {
                    raw.push((s, *tick, *key));
                }
            }
            _ => {}
        }
    }
    raw.sort_by_key(|r| r.0);
    let mut notes = Vec::new();
    let mut li = 0usize;
    for (s, e, key) in raw {
        // ノート開始以前で最後の歌詞（同じ tick を優先）
        let mut lyric = None;
        while li < lyrics.len() && lyrics[li].0 <= s {
            if lyrics[li].0 + (smf.division as u64 / 8) >= s {
                lyric = Some(lyrics[li].1.clone());
            }
            li += 1;
        }
        let lyric = lyric.unwrap_or_else(|| if has_lyrics { "ー".into() } else { "あ".into() });
        notes.push(RawNote { start_s: tm.tick_to_sec(s as f64), end_s: tm.tick_to_sec(e as f64), pitch: key as f64, lyric });
    }
    let names = note_tracks.iter().map(|t| track_name(t)).collect();
    Ok(Sequence { notes, track_count: note_tracks.len(), track_names: names })
}

pub fn read(path: &Path, track: usize) -> Result<Sequence> {
    let bytes = std::fs::read(path)?;
    let smf = parse_smf(&bytes)?;
    let texts = vsq_texts(&smf);
    if texts.iter().any(|t| t.contains("[EventList]")) {
        return read_vsq_like(&smf, &texts, track);
    }
    read_standard(&smf, track)
}
