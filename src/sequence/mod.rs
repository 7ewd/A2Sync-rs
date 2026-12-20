//! 歌唱シーケンスファイルの読み込み（UtaFormatix3 が読み込める形式のうち DV / TSSLN 以外）

mod json_formats;
mod midi;
mod musicxml;
mod svp;
mod ust;
mod vsqx;

/// 読み込める拡張子
pub const EXTENSIONS: &[&str] = &[
    "ust", "ustx", "vsqx", "vsq", "vpr", "mid", "midi", "musicxml", "xml", "mxl", "svp", "s5p", "ccs", "ppsf", "ufdata",
];

use anyhow::{bail, Result};
use std::path::Path;

/// 読み込んだままのノート（歌詞は未正規化）
#[derive(Debug, Clone)]
pub struct RawNote {
    pub start_s: f64,
    pub end_s: f64,
    /// MIDI ノート番号 (60 = C4)
    pub pitch: f64,
    pub lyric: String,
}

#[derive(Debug, Clone)]
pub struct Sequence {
    pub notes: Vec<RawNote>,
    pub track_count: usize,
    pub track_names: Vec<String>,
}

/// テンポマップ（tick 単位）
#[derive(Debug, Clone)]
pub struct TempoMap {
    /// 4 分音符あたりの tick 数
    pub resolution: f64,
    /// (tick, bpm) を tick 昇順で
    pub points: Vec<(f64, f64)>,
}

impl TempoMap {
    pub fn new(resolution: f64, mut points: Vec<(f64, f64)>) -> Self {
        points.retain(|p| p.1 > 0.0 && p.1.is_finite());
        points.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        if points.is_empty() || points[0].0 > 0.0 {
            let bpm = points.first().map(|p| p.1).unwrap_or(120.0);
            points.insert(0, (0.0, bpm));
        }
        // 同一 tick は後勝ち
        let mut dedup: Vec<(f64, f64)> = Vec::new();
        for p in points {
            if let Some(last) = dedup.last_mut() {
                if (last.0 - p.0).abs() < 1e-9 {
                    *last = p;
                    continue;
                }
            }
            dedup.push(p);
        }
        Self { resolution, points: dedup }
    }

    pub fn tick_to_sec(&self, tick: f64) -> f64 {
        let mut sec = 0.0;
        for (i, &(t0, bpm)) in self.points.iter().enumerate() {
            let t1 = self.points.get(i + 1).map(|p| p.0).unwrap_or(f64::INFINITY);
            if tick <= t0 {
                break;
            }
            let seg_end = tick.min(t1);
            sec += (seg_end - t0) / self.resolution * 60.0 / bpm;
            if tick <= t1 {
                break;
            }
        }
        sec
    }
}

/// 拡張子から判別して読み込む。track は 1 始まり。
pub fn load(path: &Path, track: usize) -> Result<Sequence> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut seq = match ext.as_str() {
        "ust" => ust::read(path)?,
        "vsqx" => vsqx::read(path, track)?,
        "musicxml" | "xml" | "mxl" => musicxml::read(path, track)?,
        "svp" => svp::read(path, track)?,
        "s5p" => svp::read_s5p(path, track)?,
        "ustx" => json_formats::read_ustx(path, track)?,
        "vpr" => json_formats::read_vpr(path, track)?,
        "ppsf" => json_formats::read_ppsf(path, track)?,
        "ufdata" => json_formats::read_ufdata(path, track)?,
        "ccs" => json_formats::read_ccs(path, track)?,
        "vsq" | "mid" | "midi" => midi::read(path, track)?,
        _ => bail!("対応していない拡張子です: .{ext}（対応: {}）", EXTENSIONS.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(" ")),
    };
    seq.notes.retain(|n| n.end_s > n.start_s + 1e-6);
    seq.notes
        .sort_by(|a, b| a.start_s.partial_cmp(&b.start_s).unwrap());
    // 重なりを解消（後のノートの開始で前のノートを切る）
    for i in 1..seq.notes.len() {
        let next_start = seq.notes[i].start_s;
        let prev = &mut seq.notes[i - 1];
        if prev.end_s > next_start {
            prev.end_s = next_start;
        }
    }
    seq.notes.retain(|n| n.end_s > n.start_s + 1e-6);
    if seq.notes.is_empty() {
        bail!("ノートが見つかりませんでした（トラック番号を確認してください）");
    }
    Ok(seq)
}

/// テキストファイルを UTF-8 / Shift_JIS 自動判別で読む
pub fn read_text_auto(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path)?;
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&bytes);
    if let Ok(s) = std::str::from_utf8(bytes) {
        return Ok(s.to_string());
    }
    let (s, _, _) = encoding_rs::SHIFT_JIS.decode(bytes);
    Ok(s.into_owned())
}
