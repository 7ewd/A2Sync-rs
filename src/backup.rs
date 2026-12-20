//! 実行中に書き換えるユーザーファイル（ユーザー辞書・アプリ設定）のバックアップと復元。
//! 異常終了しても次回起動時に復元できるよう、exe と同じフォルダの backup/ に保存する。

use crate::ctx::{exe_dir, Ctx};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Default)]
struct Manifest {
    items: Vec<Item>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Item {
    name: String,
    path: PathBuf,
    existed: bool,
}

fn dir() -> PathBuf {
    exe_dir().join("backup")
}

fn manifest_path() -> PathBuf {
    dir().join("manifest.json")
}

fn load() -> Manifest {
    std::fs::read(manifest_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn store(m: &Manifest) -> Result<()> {
    std::fs::create_dir_all(dir())?;
    std::fs::write(manifest_path(), serde_json::to_vec_pretty(m)?)?;
    Ok(())
}

/// 書き換え前に退避する（既に退避済みなら何もしない）
pub fn save(name: &str, path: &Path) -> Result<()> {
    let mut m = load();
    if m.items.iter().any(|i| i.name == name) {
        return Ok(());
    }
    std::fs::create_dir_all(dir())?;
    let existed = path.exists();
    if existed {
        std::fs::copy(path, dir().join(format!("{name}.bak")))?;
    }
    m.items.push(Item { name: name.into(), path: path.to_path_buf(), existed });
    store(&m)
}

/// 退避したファイルを元に戻す
pub fn restore(name: &str, ctx: &Ctx) -> Result<()> {
    let mut m = load();
    let Some(pos) = m.items.iter().position(|i| i.name == name) else { return Ok(()) };
    let item = m.items[pos].clone();
    let bak = dir().join(format!("{name}.bak"));
    if item.existed {
        std::fs::copy(&bak, &item.path)?;
        let _ = std::fs::remove_file(&bak);
    } else if item.path.exists() {
        std::fs::remove_file(&item.path)?;
    }
    ctx.log(&format!("元に戻しました: {}", item.path.display()));
    m.items.remove(pos);
    store(&m)
}

pub fn pending() -> Vec<String> {
    load().items.into_iter().map(|i| i.name).collect()
}

/// 前回の異常終了で残ったバックアップを復元する
pub fn recover_all(ctx: &Ctx) {
    for name in pending() {
        ctx.log(&format!("前回の実行で書き換えたファイルを復元します: {name}"));
        if let Err(e) = restore(&name, ctx) {
            ctx.log(&format!("復元に失敗しました ({name}): {e:#}"));
        }
    }
}
