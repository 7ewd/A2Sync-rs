//! A.I.VOICE2 が書き出す .lab（HTK 形式、100ns 単位）の読み書き

use anyhow::Result;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct Phoneme {
    pub start: f64,
    pub end: f64,
    pub ph: String,
}

#[derive(Debug, Clone)]
pub struct LabMora {
    /// 子音を含むモーラの開始時刻
    #[allow(dead_code)]
    pub start: f64,
    pub vowel_start: f64,
    pub end: f64,
    pub phonemes: Vec<String>,
}

pub fn read_lab(path: &Path) -> Result<Vec<Phoneme>> {
    let text = crate::sequence::read_text_auto(path)?;
    let mut out = Vec::new();
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let (Some(a), Some(b), Some(p)) = (it.next(), it.next(), it.next()) else { continue };
        let (Ok(a), Ok(b)) = (a.parse::<f64>(), b.parse::<f64>()) else { continue };
        out.push(Phoneme { start: a / 1e7, end: b / 1e7, ph: p.to_string() });
    }
    Ok(out)
}

pub fn write_lab(path: &Path, phs: &[Phoneme]) -> Result<()> {
    let mut s = String::new();
    for p in phs {
        s.push_str(&format!("{} {} {}\n", (p.start * 1e7).round() as i64, (p.end * 1e7).round() as i64, p.ph));
    }
    std::fs::write(path, s)?;
    Ok(())
}

fn is_pause(p: &str) -> bool {
    matches!(p.to_ascii_lowercase().as_str(), "pau" | "sil" | "sp" | "br")
}

fn is_mora_final(p: &str) -> bool {
    matches!(p, "a" | "i" | "u" | "e" | "o" | "A" | "I" | "U" | "E" | "O" | "N" | "Q" | "cl" | "q")
}

/// 音素列をモーラにまとめる（母音・撥音・促音で 1 モーラが終わる）
pub fn group_moras(phs: &[Phoneme]) -> Vec<LabMora> {
    let mut out: Vec<LabMora> = Vec::new();
    let mut pending: Vec<&Phoneme> = Vec::new();
    for p in phs {
        if is_pause(&p.ph) {
            if !pending.is_empty() {
                // 母音の無い子音は直前のモーラに含める
                if let Some(last) = out.last_mut() {
                    last.end = pending.last().unwrap().end;
                    last.phonemes.extend(pending.iter().map(|q| q.ph.clone()));
                }
                pending.clear();
            }
            continue;
        }
        if is_mora_final(&p.ph) {
            let start = pending.first().map(|q| q.start).unwrap_or(p.start);
            let mut phonemes: Vec<String> = pending.iter().map(|q| q.ph.clone()).collect();
            phonemes.push(p.ph.clone());
            out.push(LabMora { start, vowel_start: p.start, end: p.end, phonemes });
            pending.clear();
        } else {
            pending.push(p);
        }
    }
    if !pending.is_empty() {
        if let Some(last) = out.last_mut() {
            last.end = pending.last().unwrap().end;
        }
    }
    out
}
