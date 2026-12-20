use super::{RawNote, Sequence, TempoMap};
use anyhow::{Context, Result};
use serde_json::Value;
use std::path::Path;

/// 4 分音符あたりの blick 数
const BLICKS_PER_QUARTER: f64 = 705_600_000.0;

fn f(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(|x| x.as_f64()).unwrap_or(0.0)
}

pub fn read(path: &Path, track: usize) -> Result<Sequence> {
    let bytes = std::fs::read(path)?;
    // 末尾の NUL や BOM を除去
    let mut b: &[u8] = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&bytes);
    while let Some((&last, rest)) = b.split_last() {
        if last == 0 || last.is_ascii_whitespace() {
            b = rest;
        } else {
            break;
        }
    }
    let json: Value = serde_json::from_slice(b).context("SVP の JSON 解析に失敗しました")?;
    let mut tempos = Vec::new();
    if let Some(arr) = json.pointer("/time/tempo").and_then(|t| t.as_array()) {
        for t in arr {
            tempos.push((f(t, "position") / BLICKS_PER_QUARTER, f(t, "bpm")));
        }
    }
    let tm = TempoMap::new(1.0, tempos);
    let mut tracks: Vec<&Value> = json
        .get("tracks")
        .and_then(|t| t.as_array())
        .context("tracks がありません")?
        .iter()
        .collect();
    tracks.sort_by_key(|t| t.get("dispOrder").and_then(|d| d.as_i64()).unwrap_or(0));
    let track_names = tracks
        .iter()
        .map(|t| t.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string())
        .collect();
    let tr = *tracks
        .get(track.saturating_sub(1))
        .with_context(|| format!("トラック {track} が存在しません（全 {} トラック）", tracks.len()))?;
    let library: Vec<&Value> = json.get("library").and_then(|l| l.as_array()).map(|a| a.iter().collect()).unwrap_or_default();

    let mut out = Vec::new();
    let mut push_group = |group: &Value, blick_offset: f64, pitch_offset: f64| {
        if let Some(notes) = group.get("notes").and_then(|n| n.as_array()) {
            for n in notes {
                let onset = f(n, "onset") + blick_offset;
                let dur = f(n, "duration");
                let lyric = n.get("lyrics").and_then(|l| l.as_str()).unwrap_or("").to_string();
                out.push(RawNote {
                    start_s: tm.tick_to_sec(onset / BLICKS_PER_QUARTER),
                    end_s: tm.tick_to_sec((onset + dur) / BLICKS_PER_QUARTER),
                    pitch: f(n, "pitch") + pitch_offset,
                    lyric,
                });
            }
        }
    };
    if let Some(main) = tr.get("mainGroup") {
        let r = tr.get("mainRef");
        let bo = r.map(|r| f(r, "blickOffset")).unwrap_or(0.0);
        let po = r.map(|r| f(r, "pitchOffset")).unwrap_or(0.0);
        push_group(main, bo, po);
    }
    if let Some(refs) = tr.get("groups").and_then(|g| g.as_array()) {
        for r in refs {
            if r.get("isMuted").and_then(|m| m.as_bool()).unwrap_or(false) {
                continue;
            }
            let gid = r.get("groupID").and_then(|g| g.as_str()).unwrap_or("");
            if let Some(g) = library.iter().find(|g| g.get("uuid").and_then(|u| u.as_str()) == Some(gid)) {
                push_group(g, f(r, "blickOffset"), f(r, "pitchOffset"));
            }
        }
    }
    Ok(Sequence { notes: out, track_count: tracks.len(), track_names })
}

/// Synthesizer V（旧形式 .s5p）。時間単位は .svp と同じ blick。
pub fn read_s5p(path: &Path, track: usize) -> Result<Sequence> {
    let bytes = std::fs::read(path)?;
    let text = String::from_utf8_lossy(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&bytes)).into_owned();
    // 末尾のゴミを除く（最後の '}' まで）
    let end = text.rfind('}').map(|i| i + 1).unwrap_or(text.len());
    let json: Value = serde_json::from_str(&text[..end]).context("S5P の JSON 解析に失敗しました")?;
    let tempos = json
        .get("tempo")
        .and_then(|t| t.as_array())
        .map(|a| a.iter().map(|t| (f(t, "position") / BLICKS_PER_QUARTER, f(t, "beatPerMinute"))).collect())
        .unwrap_or_default();
    let tm = TempoMap::new(1.0, tempos);
    let mut tracks: Vec<&Value> = json.get("tracks").and_then(|t| t.as_array()).context("tracks がありません")?.iter().collect();
    tracks.sort_by_key(|t| t.get("displayOrder").and_then(|d| d.as_i64()).unwrap_or(0));
    let tr = *tracks
        .get(track.saturating_sub(1))
        .with_context(|| format!("トラック {track} が存在しません（全 {} トラック）", tracks.len()))?;
    let notes = tr
        .get("notes")
        .and_then(|n| n.as_array())
        .map(|a| {
            a.iter()
                .filter(|n| !n.is_null())
                .map(|n| {
                    let on = f(n, "onset");
                    RawNote {
                        start_s: tm.tick_to_sec(on / BLICKS_PER_QUARTER),
                        end_s: tm.tick_to_sec((on + f(n, "duration")) / BLICKS_PER_QUARTER),
                        pitch: f(n, "pitch"),
                        lyric: n.get("lyric").and_then(|l| l.as_str()).unwrap_or("").to_string(),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let names = tracks.iter().map(|t| t.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string()).collect();
    Ok(Sequence { notes, track_count: tracks.len(), track_names: names })
}
