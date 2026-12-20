//! ノート列 → フレーズ（A.I.VOICE2 のテキストブロック単位）への変換。
//!
//! - 休符でフレーズを区切る
//! - 短い休符は無視（前のノートを伸ばす）／促音「っ」に置換
//! - 長いノートは長音符「ー」を足してモーラ数を増やす
//! - 各モーラに「母音開始時刻」基準の目標区間とピッチを割り当てる

use crate::kana;
use crate::sequence::RawNote;
use serde::{Deserialize, Serialize};

/// 話速 1.0 での子音+母音 1 モーラのおおよその長さ (s)
pub const BASE_CV: f64 = 0.16;
/// 話速 1.0 での長音 1 モーラのおおよその長さ (s)
pub const BASE_V: f64 = 0.09;

pub const SPEED_MIN: f64 = 0.5;
pub const SPEED_MAX: f64 = 4.0;
pub const PITCH_MIN: f64 = 0.5;
pub const PITCH_MAX: f64 = 2.0;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ProjectSettings {
    /// 目標話速：先頭
    pub target_head: f64,
    /// 目標話速：中間（長音の末尾以外）
    pub target_middle: f64,
    /// 目標話速：末尾（長音の末尾）
    pub target_tail: f64,
    /// 先頭の目標話速を強制する
    pub force_target_head: bool,
    /// 長音数を増やす基準倍数
    pub allow_target_multi: f64,
    /// 休符前の音を伸ばす (s)
    pub additional_time_for_exhaled_breath: f64,
    /// 促音前の音を伸ばす (s)
    pub additional_time_for_exhaled_breath_consonant: f64,
    /// 基準より短い休符のスキップ (s)
    pub skip_short_rest_line: f64,
    /// 基準より短い休符を促音に変換 (s)
    pub consonant_line: f64,
    /// 抑揚値を 0 にする
    pub emph_force_0: bool,
    /// 音高オフセット（半音）
    pub pitch_offset: i32,
}

impl Default for ProjectSettings {
    fn default() -> Self {
        Self {
            target_head: 1.5,
            target_middle: 0.5,
            target_tail: 1.0,
            force_target_head: false,
            allow_target_multi: 2.0,
            additional_time_for_exhaled_breath: 0.08,
            additional_time_for_exhaled_breath_consonant: 0.01,
            skip_short_rest_line: 0.08,
            consonant_line: 0.15,
            emph_force_0: true,
            pitch_offset: 0,
        }
    }
}

impl ProjectSettings {
    pub fn clamp(&mut self) {
        self.target_head = self.target_head.clamp(0.5, 4.0);
        self.target_middle = self.target_middle.clamp(0.5, 4.0);
        self.target_tail = self.target_tail.clamp(0.5, 4.0);
        self.allow_target_multi = self.allow_target_multi.clamp(1.5, 3.0);
        self.additional_time_for_exhaled_breath = self.additional_time_for_exhaled_breath.clamp(0.0, 1.0);
        self.additional_time_for_exhaled_breath_consonant = self.additional_time_for_exhaled_breath_consonant.clamp(0.0, 1.0);
        self.skip_short_rest_line = self.skip_short_rest_line.clamp(0.0, 1.0);
        self.consonant_line = self.consonant_line.clamp(0.0, 5.0);
        self.pitch_offset = self.pitch_offset.clamp(-48, 48);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MoraRole {
    /// ノートの先頭（歌詞そのもの）
    Head,
    /// 長音（末尾以外）
    Middle,
    /// 長音の末尾
    Tail,
    /// 休符から変換した促音
    Sokuon,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mora {
    /// ひらがなモーラ、または「ー」「っ」「ん」
    pub kana: String,
    pub note_index: usize,
    pub role: MoraRole,
    /// 目標区間（母音開始 → 次モーラの母音開始）。絶対時刻 (s)
    pub target_start: f64,
    pub target_end: f64,
    /// 目標音高（MIDI ノート番号、オフセット適用済み）
    pub pitch: f64,
}

impl Mora {
    pub fn target_len(&self) -> f64 {
        (self.target_end - self.target_start).max(0.01)
    }
    /// 話速 1.0 での想定長さ
    pub fn nominal_len(&self) -> f64 {
        match self.role {
            MoraRole::Head if self.kana != "ー" => BASE_CV,
            _ => BASE_V,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhraseNote {
    pub lyric: String,
    pub start_s: f64,
    pub end_s: f64,
    pub pitch: f64,
    pub n_long: usize,
    pub sokuon_after: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Phrase {
    pub index: usize,
    pub notes: Vec<PhraseNote>,
    pub moras: Vec<Mora>,
    /// テキストブロックに入れる文字列（ひらがな + ー）
    pub text: String,
}

impl Phrase {
    pub fn start_s(&self) -> f64 {
        self.moras.first().map(|m| m.target_start).unwrap_or(0.0)
    }
    pub fn end_s(&self) -> f64 {
        self.moras.last().map(|m| m.target_end).unwrap_or(0.0)
    }
}

#[derive(Debug, Clone)]
struct Note {
    start: f64,
    end: f64,
    pitch: f64,
    kana: String, // 1 モーラ
    sokuon_after: bool,
    /// 促音開始時刻（sokuon_after の場合）
    sokuon_start: f64,
    phrase_break_after: bool,
}

fn mora_weight(m: &str) -> f64 {
    match m {
        "っ" => 0.3,
        _ => 1.0,
    }
}

/// ノート列からフレーズを作る
pub fn build_phrases(raw: &[RawNote], ps: &ProjectSettings) -> Vec<Phrase> {
    // 1. 歌詞の正規化と 1 ノート 1 モーラへの分割
    let mut notes: Vec<Note> = Vec::new();
    for r in raw {
        let Some(lyric) = kana::normalize_lyric(&r.lyric) else { continue };
        let moras = kana::split_moras(&lyric);
        if moras.is_empty() {
            continue;
        }
        let total_w: f64 = moras.iter().map(|m| mora_weight(m)).sum();
        let mut t = r.start_s;
        let len = r.end_s - r.start_s;
        for m in moras {
            let d = len * mora_weight(&m) / total_w;
            notes.push(Note {
                start: t,
                end: t + d,
                pitch: r.pitch + ps.pitch_offset as f64,
                kana: m,
                sokuon_after: false,
                sokuon_start: 0.0,
                phrase_break_after: false,
            });
            t += d;
        }
    }
    if notes.is_empty() {
        return Vec::new();
    }
    // 2. 休符の処理
    let n = notes.len();
    for i in 0..n {
        if i + 1 == n {
            notes[i].phrase_break_after = true;
            break;
        }
        let gap = notes[i + 1].start - notes[i].end;
        if gap <= 1e-6 {
            continue;
        }
        if gap < ps.skip_short_rest_line {
            notes[i].end = notes[i + 1].start;
        } else if gap < ps.consonant_line && notes[i].kana != "っ" {
            let extra = ps.additional_time_for_exhaled_breath_consonant.min(gap * 0.5);
            notes[i].sokuon_after = true;
            notes[i].sokuon_start = notes[i].end + extra;
            notes[i].end = notes[i + 1].start;
        } else {
            notes[i].phrase_break_after = true;
        }
    }
    // 3. フレーズ分割
    let mut groups: Vec<Vec<Note>> = Vec::new();
    let mut cur: Vec<Note> = Vec::new();
    for note in notes {
        let brk = note.phrase_break_after;
        // フレーズ先頭の「ー」「っ」は発音できないので捨てる
        if cur.is_empty() && (note.kana == "ー" || note.kana == "っ") {
            if brk {
                continue;
            }
            continue;
        }
        cur.push(note);
        if brk {
            groups.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        groups.push(cur);
    }
    // 4. 各フレーズのモーラ構成
    let mut phrases = Vec::new();
    let next_starts: Vec<f64> = groups.iter().skip(1).map(|g| g[0].start).chain(std::iter::once(f64::INFINITY)).collect();
    for (gi, g) in groups.into_iter().enumerate() {
        let next_phrase_start = next_starts[gi];
        let mut moras: Vec<Mora> = Vec::new();
        let mut pnotes: Vec<PhraseNote> = Vec::new();
        let last = g.len() - 1;
        for (ni, note) in g.iter().enumerate() {
            let s = note.start;
            // 母音を伸ばせる終端
            let mut e = if note.sokuon_after { note.sokuon_start } else { note.end };
            if ni == last {
                e = (note.end + ps.additional_time_for_exhaled_breath).min(next_phrase_start - 0.02).max(note.end);
            }
            let l = (e - s).max(0.02);
            let head_nominal = BASE_CV / ps.target_head;
            let can_long = !matches!(note.kana.as_str(), "っ");
            // 先頭モーラだけで「想定長 × 基準倍数」を超える場合に長音を足す
            let n_long = if can_long && l > ps.allow_target_multi * head_nominal {
                let rem = l - head_nominal;
                (rem / (ps.allow_target_multi * BASE_V)).ceil().max(1.0) as usize
            } else {
                0
            };
            // 目標区間の割り当て
            let mut spans: Vec<(MoraRole, f64)> = Vec::new();
            if n_long == 0 {
                spans.push((MoraRole::Head, l));
            } else {
                let head = head_nominal.min(l * 0.6);
                let rest = l - head;
                spans.push((MoraRole::Head, head));
                if n_long == 1 {
                    spans.push((MoraRole::Tail, rest));
                } else {
                    let tail_nominal = BASE_V / ps.target_tail;
                    let mid_each = (rest - tail_nominal) / (n_long - 1) as f64;
                    if mid_each < BASE_V / SPEED_MAX * 2.0 {
                        let each = rest / n_long as f64;
                        for _ in 0..n_long - 1 {
                            spans.push((MoraRole::Middle, each));
                        }
                        spans.push((MoraRole::Tail, each));
                    } else {
                        for _ in 0..n_long - 1 {
                            spans.push((MoraRole::Middle, mid_each));
                        }
                        spans.push((MoraRole::Tail, tail_nominal));
                    }
                }
            }
            let mut t = s;
            for (k, (role, d)) in spans.into_iter().enumerate() {
                moras.push(Mora {
                    kana: if k == 0 { note.kana.clone() } else { "ー".into() },
                    note_index: ni,
                    role,
                    target_start: t,
                    target_end: t + d,
                    pitch: note.pitch,
                });
                t += d;
            }
            if note.sokuon_after {
                moras.push(Mora {
                    kana: "っ".into(),
                    note_index: ni,
                    role: MoraRole::Sokuon,
                    target_start: t,
                    target_end: note.end,
                    pitch: note.pitch,
                });
            }
            pnotes.push(PhraseNote {
                lyric: note.kana.clone(),
                start_s: s,
                end_s: if ni == last { e } else { note.end },
                pitch: note.pitch,
                n_long,
                sokuon_after: note.sokuon_after,
            });
        }
        let text: String = moras.iter().map(|m| m.kana.as_str()).collect();
        phrases.push(Phrase { index: gi, notes: pnotes, moras, text });
    }
    phrases
}

/// 初期話速（話速 1.0 での想定長さ ÷ 目標長さ）
pub fn initial_speed(m: &Mora, ps: &ProjectSettings) -> f64 {
    if m.role == MoraRole::Head && ps.force_target_head {
        return ps.target_head;
    }
    (m.nominal_len() / m.target_len()).clamp(SPEED_MIN, SPEED_MAX)
}

pub fn midi_to_hz(n: f64) -> f64 {
    440.0 * 2f64.powf((n - 69.0) / 12.0)
}

pub fn note_name(n: f64) -> String {
    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    let r = n.round() as i32;
    format!("{}{}", NAMES[r.rem_euclid(12) as usize], r.div_euclid(12) - 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rn(s: f64, e: f64, l: &str) -> RawNote {
        RawNote { start_s: s, end_s: e, pitch: 60.0, lyric: l.into() }
    }
    #[test]
    fn phrases() {
        let ps = ProjectSettings::default();
        let raw = vec![
            rn(0.0, 0.25, "さ"),
            rn(0.25, 0.5, "く"),
            rn(0.5, 1.5, "ら"),
            rn(1.6, 1.8, "あ"), // 0.1 の休符 → 促音
            rn(1.8, 2.0, "R"),
            rn(3.0, 3.2, "か"),
        ];
        let p = build_phrases(&raw, &ps);
        assert_eq!(p.len(), 2);
        assert!(p[0].text.starts_with("さー"));
        assert!(p[0].text.contains("らーー"));
        assert!(p[0].text.contains("っ"));
        assert!(p[1].text.starts_with("か"));
    }
}
