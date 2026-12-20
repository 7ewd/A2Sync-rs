//! JSON / YAML / XML 系の形式
//! - .vpr    VOCALOID5/6（zip 内 Project/sequence.json、480 tick/4分）
//! - .ppsf   Piapro Studio NT（zip 内 ppsf.json、480 tick/4分）
//! - .ufdata UtaFormatix データ（JSON、480 tick/4分）
//! - .ustx   OpenUtau（YAML、resolution 既定 480）
//! - .ccs    CeVIO（XML、960 tick/4分、先頭 1 小節はプリメジャー）

use super::{read_text_auto, RawNote, Sequence, TempoMap};
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::io::Read;
use std::path::Path;

fn f(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(|x| x.as_f64()).unwrap_or(0.0)
}

fn s(v: &Value, key: &str) -> String {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

fn arr<'a>(v: &'a Value, key: &str) -> Vec<&'a Value> {
    v.get(key).and_then(|x| x.as_array()).map(|a| a.iter().collect()).unwrap_or_default()
}

fn zip_json(path: &Path, names: &[&str]) -> Result<Value> {
    let bytes = std::fs::read(path)?;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).context("zip として開けません（古い形式には対応していません）")?;
    for n in names {
        if let Ok(mut f) = zip.by_name(n) {
            let mut buf = Vec::new();
            f.read_to_end(&mut buf)?;
            let b = buf.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&buf);
            return Ok(serde_json::from_slice(b)?);
        }
    }
    bail!("{} が見つかりません", names.join(" / "))
}

fn pick<'a>(tracks: &'a [Value], track: usize) -> Result<&'a Value> {
    tracks
        .get(track.saturating_sub(1))
        .with_context(|| format!("トラック {track} が存在しません（全 {} トラック）", tracks.len()))
}

pub fn read_vpr(path: &Path, track: usize) -> Result<Sequence> {
    let v = zip_json(path, &["Project/sequence.json", "Project\\sequence.json"])?;
    let tempos = v
        .pointer("/masterTrack/tempo/events")
        .and_then(|e| e.as_array())
        .map(|a| a.iter().map(|e| (f(e, "pos"), f(e, "value") / 100.0)).collect())
        .unwrap_or_default();
    let tm = TempoMap::new(480.0, tempos);
    let tracks: Vec<Value> = v.get("tracks").and_then(|t| t.as_array()).cloned().unwrap_or_default();
    let tr = pick(&tracks, track)?;
    let mut notes = Vec::new();
    for part in arr(tr, "parts") {
        let off = f(part, "pos");
        for n in arr(part, "notes") {
            let p = off + f(n, "pos");
            notes.push(RawNote {
                start_s: tm.tick_to_sec(p),
                end_s: tm.tick_to_sec(p + f(n, "duration")),
                pitch: f(n, "number"),
                lyric: s(n, "lyric"),
            });
        }
    }
    let names = tracks.iter().map(|t| s(t, "name")).collect();
    Ok(Sequence { notes, track_count: tracks.len(), track_names: names })
}

pub fn read_ppsf(path: &Path, track: usize) -> Result<Sequence> {
    let v = zip_json(path, &["ppsf.json"])?;
    let proj = v.pointer("/ppsf/project").context("ppsf.json の形式が違います")?;
    let tempo = proj.get("tempo").cloned().unwrap_or(Value::Null);
    let mut tempos = vec![(0.0, f(&tempo, "const") / 10000.0)];
    if tempo.get("use_sequence").and_then(|u| u.as_bool()).unwrap_or(false) {
        for e in arr(&tempo, "sequence") {
            tempos.push((f(e, "tick"), f(e, "value") / 10000.0));
        }
    }
    let tm = TempoMap::new(480.0, tempos);
    let tracks: Vec<Value> = proj.get("dvl_track").and_then(|t| t.as_array()).cloned().unwrap_or_default();
    let tr = pick(&tracks, track)?;
    let mut notes = Vec::new();
    for e in arr(tr, "events") {
        if e.get("enabled").and_then(|x| x.as_bool()) == Some(false) {
            continue;
        }
        let p = f(e, "pos");
        notes.push(RawNote {
            start_s: tm.tick_to_sec(p),
            end_s: tm.tick_to_sec(p + f(e, "length")),
            pitch: f(e, "note_number"),
            lyric: s(e, "lyric"),
        });
    }
    let names = tracks.iter().map(|t| s(t, "name")).collect();
    Ok(Sequence { notes, track_count: tracks.len(), track_names: names })
}

pub fn read_ufdata(path: &Path, track: usize) -> Result<Sequence> {
    let text = read_text_auto(path)?;
    let v: Value = serde_json::from_str(&text).context("ufdata の JSON 解析に失敗しました")?;
    let proj = v.get("project").context("project がありません")?;
    let tempos = arr(proj, "tempos").iter().map(|t| (f(t, "tickPosition"), f(t, "bpm"))).collect();
    let tm = TempoMap::new(480.0, tempos);
    let tracks: Vec<Value> = proj.get("tracks").and_then(|t| t.as_array()).cloned().unwrap_or_default();
    let tr = pick(&tracks, track)?;
    let notes = arr(tr, "notes")
        .iter()
        .map(|n| RawNote {
            start_s: tm.tick_to_sec(f(n, "tickOn")),
            end_s: tm.tick_to_sec(f(n, "tickOff")),
            pitch: f(n, "key"),
            lyric: s(n, "lyric"),
        })
        .collect();
    let names = tracks.iter().map(|t| s(t, "name")).collect();
    Ok(Sequence { notes, track_count: tracks.len(), track_names: names })
}

pub fn read_ustx(path: &Path, track: usize) -> Result<Sequence> {
    let text = read_text_auto(path)?;
    let v: Value = serde_yaml::from_str(&text).context("ustx (YAML) の解析に失敗しました")?;
    let resolution = v.get("resolution").and_then(|r| r.as_f64()).unwrap_or(480.0);
    let mut tempos: Vec<(f64, f64)> = arr(&v, "tempos").iter().map(|t| (f(t, "position"), f(t, "bpm"))).collect();
    if tempos.is_empty() {
        tempos.push((0.0, v.get("bpm").and_then(|b| b.as_f64()).unwrap_or(120.0)));
    }
    let tm = TempoMap::new(resolution, tempos);
    let tracks = arr(&v, "tracks");
    let n_tracks = tracks.len().max(1);
    let idx = track.saturating_sub(1);
    if idx >= n_tracks {
        bail!("トラック {track} が存在しません（全 {n_tracks} トラック）");
    }
    let mut notes = Vec::new();
    for part in arr(&v, "voice_parts") {
        if part.get("track_no").and_then(|t| t.as_u64()).unwrap_or(0) as usize != idx {
            continue;
        }
        let off = f(part, "position");
        for n in arr(part, "notes") {
            let p = off + f(n, "position");
            // "歌詞 [音素]" 形式の音素部分を外す
            let mut lyric = s(n, "lyric");
            if let (Some(a), true) = (lyric.rfind('['), lyric.ends_with(']')) {
                let head = lyric[..a].trim().to_string();
                lyric = if head.is_empty() { lyric[a + 1..lyric.len() - 1].to_string() } else { head };
            }
            notes.push(RawNote {
                start_s: tm.tick_to_sec(p),
                end_s: tm.tick_to_sec(p + f(n, "duration")),
                pitch: f(n, "tone"),
                lyric,
            });
        }
    }
    let names = tracks.iter().map(|t| s(t, "track_name")).collect();
    Ok(Sequence { notes, track_count: n_tracks, track_names: names })
}

pub fn read_ccs(path: &Path, track: usize) -> Result<Sequence> {
    let text = read_text_auto(path)?;
    let doc = roxmltree::Document::parse(&text).context("CCS の XML 解析に失敗しました")?;
    let scene = doc.descendants().find(|n| n.has_tag_name("Scene")).context("Scene がありません")?;
    let units: Vec<roxmltree::Node> = scene
        .descendants()
        .filter(|n| n.has_tag_name("Unit") && n.attribute("Category") == Some("SingerSong"))
        .collect();
    let unit = *units
        .get(track.saturating_sub(1))
        .with_context(|| format!("トラック {track} が存在しません（全 {} トラック）", units.len()))?;
    let song = unit.children().find(|n| n.has_tag_name("Song")).context("Song がありません")?;
    let attr = |n: roxmltree::Node, k: &str| n.attribute(k).and_then(|v| v.parse::<f64>().ok());
    let tempos: Vec<(f64, f64)> = song
        .descendants()
        .filter(|n| n.has_tag_name("Sound"))
        .filter_map(|n| Some((attr(n, "Clock")?, attr(n, "Tempo")?)))
        .collect();
    let tm = TempoMap::new(960.0, tempos);
    // 先頭 1 小節はプリメジャー
    let (mut beats, mut beat_type) = (4.0, 4.0);
    if let Some(t) = song.descendants().find(|n| n.has_tag_name("Time")) {
        beats = attr(t, "Beats").unwrap_or(4.0);
        beat_type = attr(t, "BeatType").unwrap_or(4.0);
    }
    let offset = tm.tick_to_sec(960.0 * 4.0 * beats / beat_type);
    let mut notes = Vec::new();
    for n in song.descendants().filter(|n| n.has_tag_name("Note")) {
        let (Some(clock), Some(dur)) = (attr(n, "Clock"), attr(n, "Duration")) else { continue };
        let step = attr(n, "PitchStep").unwrap_or(0.0);
        let oct = attr(n, "PitchOctave").unwrap_or(4.0);
        notes.push(RawNote {
            start_s: tm.tick_to_sec(clock) - offset,
            end_s: tm.tick_to_sec(clock + dur) - offset,
            pitch: step + (oct + 1.0) * 12.0,
            lyric: n.attribute("Lyric").unwrap_or("").to_string(),
        });
    }
    let groups: Vec<roxmltree::Node> = scene.descendants().filter(|n| n.has_tag_name("Group")).collect();
    let names = units
        .iter()
        .map(|u| {
            let gid = u.attribute("Group").unwrap_or("");
            groups.iter().find(|g| g.attribute("Id") == Some(gid)).and_then(|g| g.attribute("Name")).unwrap_or("").to_string()
        })
        .collect();
    Ok(Sequence { notes, track_count: units.len(), track_names: names })
}
