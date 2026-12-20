//! A.I.VOICE2 プロジェクト (.aieprojx, version 3.1) の生成・読み取り・調声値の書き込み
//!
//! - textblocks[].text / character / imkana / tuning.slider / tuning.diffDetail
//! - diffDetail.sentenceList[].accentList[].moraList[] = { mora: "サ", parameter: { speed?, pitch?, styles: {} } }
//! - parameter の値はスライダー値との差分（表示値 = slider + diff）
//! - imkana（解析結果）と diffDetail の構造が一致しないとエディタは読み込みを拒否するため、
//!   最初は imkana を空（plain）で渡し、エディタに解析させてから保存したものを使う。

use super::CharacterPreset;
use crate::phrase::{Phrase, ProjectSettings};
use serde_json::{json, Value};

pub const PROJECT_VERSION: &str = "3.1";

pub fn empty_imkana() -> String {
    r#"{"header":{"contentType":"imkana","version":[1,0,0],"encryption":"plain"},"body":{"sentences":[]}}"#.to_string()
}

/// 解析前の最小構成のプロジェクト
pub fn build_initial(phrases: &[Phrase], preset: &CharacterPreset, ps: &ProjectSettings) -> Value {
    let tbs: Vec<Value> = phrases
        .iter()
        .map(|p| {
            json!({
                "engine": if preset.engine.is_empty() { "AITalk" } else { preset.engine.as_str() },
                "character": preset.name,
                "text": p.text,
                "imkana": empty_imkana(),
                "tuning": {
                    "slider": {
                        "volume": preset.volume,
                        "speed": 1.0,
                        "pitch": 1.0,
                        "emph": if ps.emph_force_0 { 0.0 } else { preset.emph },
                        "styles": {}
                    },
                    "diffDetail": { "sentenceList": [] }
                }
            })
        })
        .collect();
    json!({ "version": PROJECT_VERSION, "textblocks": tbs })
}

pub fn textblocks(v: &Value) -> Vec<&Value> {
    v.get("textblocks").and_then(|t| t.as_array()).map(|a| a.iter().collect()).unwrap_or_default()
}

/// テキストブロックのモーラ列（カタカナ）
pub fn block_moras(tb: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for s in tb.pointer("/tuning/diffDetail/sentenceList").and_then(|s| s.as_array()).into_iter().flatten() {
        for a in s.get("accentList").and_then(|a| a.as_array()).into_iter().flatten() {
            for m in a.get("moraList").and_then(|m| m.as_array()).into_iter().flatten() {
                out.push(m.get("mora").and_then(|m| m.as_str()).unwrap_or("").to_string());
            }
        }
    }
    out
}

pub fn is_analyzed(tb: &Value) -> bool {
    !block_moras(tb).is_empty()
}

/// 調声値（実効値）をモーラごとに書き込む。speeds/pitches はエディタ側モーラ順。
pub fn apply_tuning(tb: &mut Value, speeds: &[f64], pitches: &[f64], preset: &CharacterPreset, ps: &ProjectSettings) {
    // スライダー
    if let Some(slider) = tb.pointer_mut("/tuning/slider") {
        slider["speed"] = json!(1.0);
        slider["pitch"] = json!(1.0);
        slider["volume"] = json!(preset.volume);
        slider["emph"] = json!(if ps.emph_force_0 { 0.0 } else { preset.emph });
        if let Some(styles) = slider.get_mut("styles").and_then(|s| s.as_object_mut()) {
            for (id, val) in &preset.styles {
                if let Some(st) = styles.get_mut(id) {
                    st["value"] = json!(val);
                }
            }
        }
    }
    let mut i = 0usize;
    if let Some(sl) = tb.pointer_mut("/tuning/diffDetail/sentenceList").and_then(|s| s.as_array_mut()) {
        for s in sl {
            for a in s.get_mut("accentList").and_then(|a| a.as_array_mut()).into_iter().flatten() {
                for m in a.get_mut("moraList").and_then(|m| m.as_array_mut()).into_iter().flatten() {
                    let sp = speeds.get(i).copied().unwrap_or(1.0);
                    let pi = pitches.get(i).copied().unwrap_or(1.0);
                    let param = m
                        .as_object_mut()
                        .unwrap()
                        .entry("parameter")
                        .or_insert_with(|| json!({ "styles": {} }));
                    if let Some(obj) = param.as_object_mut() {
                        obj.insert("speed".into(), json!(round6(sp - 1.0)));
                        obj.insert("pitch".into(), json!(round6(pi - 1.0)));
                        obj.entry("styles").or_insert_with(|| json!({}));
                    }
                    i += 1;
                }
            }
        }
    }
}

fn round6(x: f64) -> f64 {
    (x * 1e6).round() / 1e6
}
