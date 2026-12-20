use super::{read_text_auto, RawNote, Sequence, TempoMap};
use anyhow::{bail, Context, Result};
use roxmltree::Node;
use std::path::Path;

fn child<'a, 'i>(n: Node<'a, 'i>, names: &[&str]) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.is_element() && names.contains(&c.tag_name().name()))
}

fn children<'a, 'i>(n: Node<'a, 'i>, names: &'a [&'a str]) -> impl Iterator<Item = Node<'a, 'i>> + 'a {
    n.children().filter(move |c| c.is_element() && names.contains(&c.tag_name().name()))
}

fn text_of(n: Option<Node>) -> String {
    n.map(|n| n.descendants().filter(|d| d.is_text()).map(|d| d.text().unwrap_or("")).collect::<String>())
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn num(n: Node, names: &[&str]) -> Option<f64> {
    text_of(child(n, names)).parse().ok()
}

pub fn read(path: &Path, track: usize) -> Result<Sequence> {
    let text = read_text_auto(path)?;
    let doc = roxmltree::Document::parse(&text).context("VSQX の XML 解析に失敗しました")?;
    let root = doc.root_element();
    let master = child(root, &["masterTrack"]).context("masterTrack がありません")?;
    let resolution = num(master, &["resolution"]).unwrap_or(480.0);
    let pre_measure = num(master, &["preMeasure"]).unwrap_or(0.0);
    let (mut nu, mut de) = (4.0, 4.0);
    if let Some(ts) = child(master, &["timeSig"]) {
        nu = num(ts, &["nu", "nume"]).unwrap_or(4.0);
        de = num(ts, &["de", "denomi"]).unwrap_or(4.0);
    }
    let mut tempos = Vec::new();
    for t in children(master, &["tempo"]) {
        let tick = num(t, &["t", "posTick"]).unwrap_or(0.0);
        let bpm = num(t, &["v", "bpm"]).unwrap_or(12000.0) / 100.0;
        tempos.push((tick, bpm));
    }
    let tm = TempoMap::new(resolution, tempos);
    let pre_ticks = pre_measure * resolution * 4.0 * nu / de;
    let offset_s = tm.tick_to_sec(pre_ticks);

    let tracks: Vec<Node> = children(root, &["vsTrack"]).collect();
    if tracks.is_empty() {
        bail!("vsTrack がありません");
    }
    let track_names: Vec<String> = tracks
        .iter()
        .map(|t| text_of(child(*t, &["name", "trackName"])))
        .collect();
    let idx = track.saturating_sub(1);
    let tr = *tracks.get(idx).with_context(|| format!("トラック {track} が存在しません（全 {} トラック）", tracks.len()))?;
    let mut notes = Vec::new();
    for part in children(tr, &["vsPart", "musicalPart"]) {
        let part_t = num(part, &["t", "posTick"]).unwrap_or(0.0);
        for n in children(part, &["note"]) {
            let t = part_t + num(n, &["t", "posTick"]).unwrap_or(0.0);
            let dur = num(n, &["dur", "durTick"]).unwrap_or(0.0);
            let nn = num(n, &["n", "noteNum"]).unwrap_or(60.0);
            let lyric = text_of(child(n, &["y", "lyric"]));
            notes.push(RawNote {
                start_s: tm.tick_to_sec(t) - offset_s,
                end_s: tm.tick_to_sec(t + dur) - offset_s,
                pitch: nn,
                lyric,
            });
        }
    }
    Ok(Sequence { notes, track_count: tracks.len(), track_names })
}
