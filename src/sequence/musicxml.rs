use super::{RawNote, Sequence, TempoMap};
use anyhow::{bail, Context, Result};
use roxmltree::Node;
use std::io::Read;
use std::path::Path;

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.is_element() && c.tag_name().name() == name)
}

fn text(n: Option<Node>) -> String {
    n.and_then(|n| n.text()).unwrap_or("").trim().to_string()
}

fn load_xml_text(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path)?;
    if bytes.starts_with(b"PK") {
        // 圧縮 MusicXML (.mxl)
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).context(".mxl の展開に失敗しました")?;
        let mut root_path: Option<String> = None;
        if let Ok(mut f) = zip.by_name("META-INF/container.xml") {
            let mut s = String::new();
            f.read_to_string(&mut s)?;
            if let Ok(doc) = roxmltree::Document::parse(&s) {
                root_path = doc
                    .descendants()
                    .find(|n| n.tag_name().name() == "rootfile")
                    .and_then(|n| n.attribute("full-path"))
                    .map(|s| s.to_string());
            }
        }
        let name = match root_path {
            Some(p) => p,
            None => (0..zip.len())
                .filter_map(|i| zip.by_index(i).ok().map(|f| f.name().to_string()))
                .find(|n| !n.starts_with("META-INF") && (n.ends_with(".xml") || n.ends_with(".musicxml")))
                .context(".mxl 内に MusicXML が見つかりません")?,
        };
        let mut f = zip.by_name(&name)?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)?;
        return Ok(decode(&buf));
    }
    Ok(decode(&bytes))
}

fn decode(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        let le = bytes[0] == 0xFF;
        let u16s: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })
            .collect();
        return String::from_utf16_lossy(&u16s);
    }
    let b = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(bytes);
    String::from_utf8_lossy(b).into_owned()
}

fn step_semitone(step: &str) -> f64 {
    match step {
        "C" => 0.0,
        "D" => 2.0,
        "E" => 4.0,
        "F" => 5.0,
        "G" => 7.0,
        "A" => 9.0,
        "B" => 11.0,
        _ => 0.0,
    }
}

struct Ev {
    start_q: f64,
    end_q: f64,
    pitch: f64,
    lyric: Option<String>,
    tie_stop: bool,
}

pub fn read(path: &Path, track: usize) -> Result<Sequence> {
    let xml = load_xml_text(path)?;
    let opt = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(&xml, opt).context("MusicXML の XML 解析に失敗しました")?;
    let root = doc.root_element();
    if root.tag_name().name() != "score-partwise" {
        bail!("score-partwise 形式の MusicXML のみ対応しています（{}）", root.tag_name().name());
    }
    let parts: Vec<Node> = root.children().filter(|c| c.is_element() && c.tag_name().name() == "part").collect();
    if parts.is_empty() {
        bail!("part がありません");
    }
    // パート名
    let mut track_names = Vec::new();
    for p in &parts {
        let id = p.attribute("id").unwrap_or("");
        let name = root
            .descendants()
            .find(|n| n.tag_name().name() == "score-part" && n.attribute("id") == Some(id))
            .map(|n| text(child(n, "part-name")))
            .unwrap_or_default();
        track_names.push(if name.is_empty() { id.to_string() } else { name });
    }
    let part = *parts
        .get(track.saturating_sub(1))
        .with_context(|| format!("トラック {track} が存在しません（全 {} パート）", parts.len()))?;

    // 歌詞を持つ最初の声部を採用
    let mut target_voice: Option<String> = None;
    for n in part.descendants().filter(|n| n.tag_name().name() == "note") {
        if child(n, "lyric").is_some() {
            target_voice = Some(text(child(n, "voice")));
            break;
        }
    }
    let target_voice = target_voice.unwrap_or_default();

    let mut divisions = 1.0;
    let mut pos = 0.0; // 4 分音符単位
    let mut tempos: Vec<(f64, f64)> = Vec::new();
    let mut evs: Vec<Ev> = Vec::new();
    for measure in part.children().filter(|c| c.is_element() && c.tag_name().name() == "measure") {
        let measure_start = pos;
        let mut measure_max = pos;
        for el in measure.children().filter(|c| c.is_element()) {
            match el.tag_name().name() {
                "attributes" => {
                    if let Ok(d) = text(child(el, "divisions")).parse::<f64>() {
                        if d > 0.0 {
                            divisions = d;
                        }
                    }
                }
                "direction" | "sound" => {
                    let sound = if el.tag_name().name() == "sound" { Some(el) } else { el.descendants().find(|n| n.tag_name().name() == "sound") };
                    if let Some(t) = sound.and_then(|s| s.attribute("tempo")).and_then(|t| t.parse::<f64>().ok()) {
                        tempos.push((pos, t));
                    } else if let Some(m) = el.descendants().find(|n| n.tag_name().name() == "metronome") {
                        if let Ok(pm) = text(child(m, "per-minute")).parse::<f64>() {
                            let unit = text(child(m, "beat-unit"));
                            let dotted = child(m, "beat-unit-dot").is_some();
                            let mut q = match unit.as_str() {
                                "half" => 2.0,
                                "eighth" => 0.5,
                                "16th" => 0.25,
                                "whole" => 4.0,
                                _ => 1.0,
                            };
                            if dotted {
                                q *= 1.5;
                            }
                            tempos.push((pos, pm * q));
                        }
                    }
                }
                "backup" => {
                    let d: f64 = text(child(el, "duration")).parse().unwrap_or(0.0);
                    pos -= d / divisions;
                    if pos < measure_start {
                        pos = measure_start;
                    }
                }
                "forward" => {
                    let d: f64 = text(child(el, "duration")).parse().unwrap_or(0.0);
                    pos += d / divisions;
                }
                "note" => {
                    if child(el, "grace").is_some() || child(el, "cue").is_some() {
                        continue;
                    }
                    let is_chord = child(el, "chord").is_some();
                    let d: f64 = text(child(el, "duration")).parse().unwrap_or(0.0) / divisions;
                    let start = if is_chord { evs.last().map(|e| e.start_q).unwrap_or(pos) } else { pos };
                    let voice = text(child(el, "voice"));
                    let voice_ok = voice.is_empty() || target_voice.is_empty() || voice == target_voice;
                    if !is_chord && voice_ok && child(el, "rest").is_none() {
                        if let Some(p) = child(el, "pitch") {
                            let step = text(child(p, "step"));
                            let alter: f64 = text(child(p, "alter")).parse().unwrap_or(0.0);
                            let octave: f64 = text(child(p, "octave")).parse().unwrap_or(4.0);
                            let midi = (octave + 1.0) * 12.0 + step_semitone(&step) + alter;
                            let tie_stop = el
                                .descendants()
                                .any(|n| matches!(n.tag_name().name(), "tie" | "tied") && n.attribute("type") == Some("stop"));
                            // 歌詞（number=1 を優先）
                            let lyrics: Vec<Node> = el.children().filter(|c| c.is_element() && c.tag_name().name() == "lyric").collect();
                            let lyr = lyrics
                                .iter()
                                .find(|l| l.attribute("number").map(|n| n == "1").unwrap_or(true))
                                .or(lyrics.first())
                                .map(|l| {
                                    l.children()
                                        .filter(|c| c.is_element() && c.tag_name().name() == "text")
                                        .map(|t| t.text().unwrap_or("").to_string())
                                        .collect::<String>()
                                })
                                .filter(|s| !s.trim().is_empty());
                            evs.push(Ev { start_q: start, end_q: start + d, pitch: midi, lyric: lyr, tie_stop });
                        }
                    }
                    if !is_chord {
                        pos += d;
                    }
                }
                _ => {}
            }
            if pos > measure_max {
                measure_max = pos;
            }
        }
        pos = measure_max;
    }
    // タイ・メリスマの処理
    let mut merged: Vec<Ev> = Vec::new();
    for e in evs {
        if let Some(prev) = merged.last_mut() {
            let contiguous = (prev.end_q - e.start_q).abs() < 1e-6;
            if e.tie_stop && e.lyric.is_none() && contiguous && (prev.pitch - e.pitch).abs() < 0.5 {
                prev.end_q = e.end_q;
                continue;
            }
        }
        merged.push(e);
    }
    let tm = TempoMap::new(1.0, tempos);
    let notes = merged
        .into_iter()
        .map(|e| RawNote {
            start_s: tm.tick_to_sec(e.start_q),
            end_s: tm.tick_to_sec(e.end_q),
            pitch: e.pitch,
            // 歌詞の無い（タイでない）ノートは前の母音を伸ばす
            lyric: e.lyric.unwrap_or_else(|| "ー".into()),
        })
        .collect();
    Ok(Sequence { notes, track_count: parts.len(), track_names })
}
