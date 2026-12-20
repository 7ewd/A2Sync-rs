//! A.I.VOICE2 Editor 関連（設定ファイル、キャラクタープリセット、プロジェクト、ユーザー辞書、UI 操作）

pub mod editor;
pub mod project;
pub mod uia;
pub mod userdic;

use anyhow::{Context, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const DEFAULT_EDITOR_EXE: &str = r"C:\Program Files\AI\AIVoice2\AIVoice2Editor\aivoice.exe";

#[cfg(windows)]
fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

pub fn documents_dir() -> PathBuf {
    #[cfg(windows)]
    if let Some(p) = known_folder(&windows::Win32::UI::Shell::FOLDERID_Documents) {
        return p;
    }
    PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join("Documents")
}

pub fn local_appdata_dir() -> PathBuf {
    std::env::var("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|_| {
        PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join("AppData").join("Local")
    })
}

pub fn characters_path() -> PathBuf {
    documents_dir().join(r"AI\A.I.VOICE Editor\2.0\characters.vpcx")
}

pub fn app_settings_path() -> PathBuf {
    local_appdata_dir().join(r"AI\A.I.VOICE Editor\2.0\app_settings.json")
}

fn file_url_to_path(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file:///")?;
    // %XX デコード
    let bytes = rest.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&rest[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    Some(PathBuf::from(String::from_utf8_lossy(&out).replace('/', "\\")))
}

pub fn user_word_dic_path() -> PathBuf {
    if let Ok(v) = read_json(&app_settings_path()) {
        if let Some(p) = v.pointer("/userdic/wdic/path").and_then(|p| p.as_str()).and_then(file_url_to_path) {
            return p;
        }
    }
    documents_dir().join(r"AI\A.I.VOICE Editor\2.0\UserDic\WordDictionaries\user.wdic")
}

/// レジストリのファイル関連付けからエディタの exe を探す
pub fn detect_editor_exe() -> PathBuf {
    #[cfg(windows)]
    {
        use windows::core::w;
        use windows::Win32::System::Registry::{RegGetValueW, HKEY_CLASSES_ROOT, RRF_RT_REG_SZ};
        let mut buf = [0u16; 1024];
        let mut len = (buf.len() * 2) as u32;
        let r = unsafe {
            RegGetValueW(
                HKEY_CLASSES_ROOT,
                w!(r"AIVoice2.Editor\shell\open\command"),
                None,
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr() as *mut _),
                Some(&mut len),
            )
        };
        if r.is_ok() {
            let s = String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]);
            let exe = if let Some(rest) = s.strip_prefix('"') {
                rest.split('"').next().unwrap_or("").to_string()
            } else {
                s.split_whitespace().next().unwrap_or("").to_string()
            };
            let p = PathBuf::from(exe);
            if p.exists() {
                return p;
            }
        }
    }
    PathBuf::from(DEFAULT_EDITOR_EXE)
}

pub fn read_json(path: &Path) -> Result<Value> {
    let bytes = std::fs::read(path).with_context(|| format!("{} を読めません", path.display()))?;
    let b = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&bytes);
    Ok(serde_json::from_slice(b).with_context(|| format!("{} の JSON 解析に失敗しました", path.display()))?)
}

pub fn write_json_compact(path: &Path, v: &Value) -> Result<()> {
    std::fs::write(path, serde_json::to_vec(v)?)?;
    Ok(())
}

/// キャラクタープリセット（characters.vpcx の 1 件）
#[derive(Debug, Clone)]
pub struct CharacterPreset {
    pub name: String,
    pub voice: String,
    pub engine: String,
    pub volume: f64,
    pub emph: f64,
    /// (style id, value)
    pub styles: Vec<(String, f64)>,
}

pub fn load_presets() -> Result<Vec<CharacterPreset>> {
    let v = read_json(&characters_path())?;
    let mut out = Vec::new();
    for c in v.get("characters").and_then(|c| c.as_array()).into_iter().flatten() {
        let t = c.get("tuning").cloned().unwrap_or(Value::Null);
        let f = |k: &str, d: f64| t.get(k).and_then(|x| x.as_f64()).unwrap_or(d);
        let styles = t
            .get("styles")
            .and_then(|s| s.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|s| Some((s.get("id")?.as_str()?.to_string(), s.get("value").and_then(|v| v.as_f64()).unwrap_or(0.0))))
                    .collect()
            })
            .unwrap_or_default();
        out.push(CharacterPreset {
            name: c.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string(),
            voice: c.get("voice").and_then(|n| n.as_str()).unwrap_or("").to_string(),
            engine: c.get("engine").and_then(|n| n.as_str()).unwrap_or("AITalk").to_string(),
            volume: f("volume", 1.0),
            emph: f("emph", 1.0),
            styles,
        });
    }
    Ok(out)
}

/// 実行中に必要なアプリ設定（書き出し時に .lab を出力、テキストブロックごとに書き出し、フォルダ選択ダイアログ等）
pub fn patch_app_settings(v: &mut Value) -> Vec<String> {
    let mut changed = Vec::new();
    let mut set = |ptr: &str, val: Value, changed: &mut Vec<String>| {
        let mut cur = &mut *v;
        let parts: Vec<&str> = ptr.trim_start_matches('/').split('/').collect();
        for (i, p) in parts.iter().enumerate() {
            if !cur.is_object() {
                *cur = Value::Object(Default::default());
            }
            let obj = cur.as_object_mut().unwrap();
            if i + 1 == parts.len() {
                if obj.get(*p) != Some(&val) {
                    obj.insert(p.to_string(), val.clone());
                    changed.push(ptr.to_string());
                }
                return;
            }
            cur = obj.entry(p.to_string()).or_insert_with(|| Value::Object(Default::default()));
        }
    };
    set("/general/language", Value::from("ja_JP"), &mut changed);
    set("/saveWave/saveLab", Value::from(true), &mut changed);
    set("/saveWave/saveText", Value::from(false), &mut changed);
    set("/saveWave/exportAllAction", Value::from("textblock"), &mut changed);
    set("/saveWave/filePathSelectionMode", Value::from("dialog"), &mut changed);
    set("/saveWave/customPause/enable", Value::from(false), &mut changed);
    changed
}

pub fn editor_version() -> Option<String> {
    read_json(&app_settings_path())
        .ok()?
        .pointer("/alreadyReadInfo/version")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}
