use super::{read_text_auto, RawNote, Sequence, TempoMap};
use anyhow::{bail, Result};
use std::path::Path;

pub fn read(path: &Path) -> Result<Sequence> {
    let text = read_text_auto(path)?;
    let mut sections: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.starts_with('[') && line.ends_with(']') {
            sections.push((line[1..line.len() - 1].to_string(), Vec::new()));
        } else if let Some((k, v)) = line.split_once('=') {
            if let Some(sec) = sections.last_mut() {
                sec.1.push((k.trim().to_string(), v.to_string()));
            }
        }
    }
    let get = |kv: &Vec<(String, String)>, key: &str| -> Option<String> {
        kv.iter().rev().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.clone())
    };
    let mut base_tempo = 120.0;
    if let Some((_, kv)) = sections.iter().find(|(n, _)| n == "#SETTING") {
        if let Some(t) = get(kv, "Tempo").and_then(|t| t.trim().parse::<f64>().ok()) {
            base_tempo = t;
        }
    }
    // (start_tick, len_tick, notenum, lyric)
    let mut raw: Vec<(f64, f64, f64, String)> = Vec::new();
    let mut tempos: Vec<(f64, f64)> = vec![(0.0, base_tempo)];
    let mut tick = 0.0;
    for (name, kv) in &sections {
        if name == "#TRACKEND" {
            break;
        }
        // [#0000] 形式のノートのみ（#PREV/#NEXT/#INSERT/#DELETE/#SETTING 等は除外）
        let is_note = name.len() > 1 && name.starts_with('#') && name[1..].chars().all(|c| c.is_ascii_digit());
        if !is_note {
            continue;
        }
        let len = get(kv, "Length").and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(0.0);
        if let Some(t) = get(kv, "Tempo").and_then(|t| t.trim().parse::<f64>().ok()) {
            tempos.push((tick, t));
        }
        let lyric = get(kv, "Lyric").unwrap_or_default();
        let nn = get(kv, "NoteNum").and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(60.0);
        raw.push((tick, len, nn, lyric));
        tick += len;
    }
    if raw.is_empty() {
        bail!("UST にノートがありません");
    }
    let tm = TempoMap::new(480.0, tempos);
    let notes = raw
        .into_iter()
        .map(|(t, l, n, lyric)| RawNote {
            start_s: tm.tick_to_sec(t),
            end_s: tm.tick_to_sec(t + l),
            pitch: n,
            lyric,
        })
        .collect();
    Ok(Sequence { notes, track_count: 1, track_names: vec!["UST".into()] })
}
