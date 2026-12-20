//! A.I.VOICE2 のユーザー単語辞書 (user.wdic) の操作
//!
//! 形式: 1 行目がヘッダ（# ComponentName=...）、以降 `品詞;見出し;優先度;読み;アクセント`
//! 例: `名詞-一般;あいうえお;2000;サクラハ;1-4:*`

use crate::kana;
use anyhow::Result;
use std::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub struct WordEntry {
    pub pos: String,
    pub head: String,
    pub priority: u32,
    pub reading: String,
    pub accent: String,
}

impl WordEntry {
    pub fn to_line(&self) -> String {
        format!("{};{};{};{};{}", self.pos, self.head, self.priority, self.reading, self.accent)
    }

    /// 歌詞用（読みをそのまま固定）の単語
    pub fn for_lyric(head: &str, accent_nucleus: u32) -> Self {
        let reading = kana::reading_kata(head);
        let moras = kana::split_moras(head).len().max(1);
        let nucleus = accent_nucleus.min(moras as u32);
        Self {
            pos: "名詞-一般".into(),
            head: head.to_string(),
            priority: 2000,
            reading,
            accent: format!("{}-{}:*", nucleus, moras),
        }
    }
}

/// 見出し・読みの上限（全角 30 文字）を超えないようにモーラ境界で分割
pub fn chunk_text(text: &str, max_chars: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for m in kana::split_moras(text) {
        if cur.chars().count() + m.chars().count() > max_chars && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        cur.push_str(&m);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn now_string() -> String {
    #[cfg(windows)]
    unsafe {
        let t = windows::Win32::System::SystemInformation::GetLocalTime();
        return format!(
            "{:04}/{:02}/{:02} {:02}:{:02}:{:02}.{:03}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
        );
    }
    #[allow(unreachable_code)]
    "2000/01/01 00:00:00.000".into()
}

/// 既存の辞書に単語を追加した内容を書き込む（同じ見出しの既存単語は置き換える）
pub fn write_with_entries(path: &Path, original: Option<&str>, entries: &[WordEntry]) -> Result<()> {
    let mut header: Option<String> = None;
    let mut lines: Vec<String> = Vec::new();
    if let Some(orig) = original {
        for (i, l) in orig.lines().enumerate() {
            let l = l.trim_end_matches('\r');
            if i == 0 && l.starts_with('#') {
                header = Some(l.to_string());
                continue;
            }
            if l.trim().is_empty() {
                continue;
            }
            let head = l.split(';').nth(1).unwrap_or("");
            if entries.iter().any(|e| e.head == head) {
                continue;
            }
            lines.push(l.to_string());
        }
    }
    for e in entries {
        lines.push(e.to_line());
    }
    let header = header.unwrap_or_else(|| {
        format!(
            "# ComponentName=\"AITalk6\" ComponentVersion=\"1.0.0.0\" UpdateDateTime=\"{}\" Type=\"Word\" Version=\"4.1\" Language=\"Japanese\" Count=\"{}\"",
            now_string(),
            lines.len()
        )
    });
    let mut s = header;
    s.push('\n');
    for l in lines {
        s.push_str(&l);
        s.push('\n');
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, s)?;
    Ok(())
}
