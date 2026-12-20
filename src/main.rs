//! A2Sync (Rust 版) — A.I.VOICE2 Editor に歌ってもらうための補助ツール
//!
//! 引数なしで GUI、引数ありで CLI として動作する。

#![windows_subsystem = "windows"]

mod aiv2;
mod audio;
mod backup;
mod ctx;
mod gui;
mod kana;
mod lab;
mod mix;
mod phrase;
mod sequence;
mod tune;
mod vslib;

use anyhow::{bail, Context, Result};
use std::path::PathBuf;

fn attach_console() {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Console::{AttachConsole, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE};
    unsafe {
        let out = GetStdHandle(STD_OUTPUT_HANDLE).unwrap_or(HANDLE::default());
        if !out.is_invalid() && !out.0.is_null() {
            return; // リダイレクト済み
        }
        if AttachConsole(ATTACH_PARENT_PROCESS).is_ok() {
            use windows::core::w;
            use windows::Win32::Foundation::GENERIC_WRITE;
            use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_WRITE, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES};
            if let Ok(h) = CreateFileW(w!("CONOUT$"), GENERIC_WRITE.0, FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) {
                let _ = SetStdHandle(STD_OUTPUT_HANDLE, h);
                let _ = SetStdHandle(STD_ERROR_HANDLE, h);
            }
        }
    }
}

const HELP: &str = "A2Sync (Rust 版)

使い方:
  a2sync                               GUI を起動
  a2sync convert <file> [--track N]    フレーズ分割の結果を表示
  a2sync presets                       キャラクタープリセット一覧
  a2sync run <file> --character <名前> [--track N] [--out DIR]
             [--iterations K] [--no-dict] [--no-stretch] [--reopen]
             [--inst 伴奏音源] [--inst-db X] [--vocal-db Y] [--inst-offset-ms Z]
             [--vocalshifter] [--vslib vslib_x64.dll] [--pitch-correction 0-100] [--work 作業フォルダ]
                                       調声・書き出しを実行（伴奏ありなら 1 本にミックス）
  a2sync mix <歌声.wav> <伴奏音源> <出力.wav> [--inst-db X] [--vocal-db Y] [--inst-offset-ms Z]
                                       ミックスだけやり直す
  a2sync probe                         A.I.VOICE2 Editor の UI 要素を表示（デバッグ用）
";

fn arg_value(args: &[String], key: &str) -> Option<String> {
    args.iter().position(|a| a == key).and_then(|i| args.get(i + 1).cloned())
}

fn cli(args: &[String]) -> Result<()> {
    let cmd = args[0].as_str();
    let rest = &args[1..];
    match cmd {
        "convert" => {
            let file = PathBuf::from(rest.first().context("ファイルを指定してください")?);
            let track = arg_value(rest, "--track").and_then(|t| t.parse().ok()).unwrap_or(1);
            let ps = phrase::ProjectSettings::default();
            let (seq, phrases) = tune::convert(&file, track, &ps)?;
            println!("ノート {} / トラック {}/{} / フレーズ {}", seq.notes.len(), track, seq.track_count, phrases.len());
            for p in &phrases {
                println!("[{:3}] {:7.2}-{:7.2}s  {}", p.index + 1, p.start_s(), p.end_s(), p.text);
                if rest.iter().any(|a| a == "-v") {
                    for m in &p.moras {
                        println!(
                            "        {:4} {:?} {:.3}-{:.3} ({:.3}s) {} spd0={:.2}",
                            m.kana,
                            m.role,
                            m.target_start,
                            m.target_end,
                            m.target_len(),
                            phrase::note_name(m.pitch),
                            phrase::initial_speed(m, &ps)
                        );
                    }
                }
            }
        }
        "presets" => {
            for p in aiv2::load_presets()? {
                println!("{}\t{}\t{:?}", p.name, p.voice, p.styles);
            }
        }
        "run" => {
            let file = PathBuf::from(rest.first().context("ファイルを指定してください")?);
            let mut cfg = tune::RunConfig { sequence_path: file, ..Default::default() };
            cfg.track = arg_value(rest, "--track").and_then(|t| t.parse().ok()).unwrap_or(1);
            cfg.character = arg_value(rest, "--character").unwrap_or_default();
            if cfg.character.is_empty() {
                cfg.character = aiv2::load_presets()?.first().map(|p| p.name.clone()).unwrap_or_default();
            }
            if let Some(o) = arg_value(rest, "--out") {
                cfg.output_dir = PathBuf::from(o);
            }
            if let Some(k) = arg_value(rest, "--iterations").and_then(|k| k.parse().ok()) {
                cfg.iterations = k;
            }
            if let Some(e) = arg_value(rest, "--editor") {
                cfg.editor_exe = PathBuf::from(e);
            }
            if let Some(p) = arg_value(rest, "--pitch-offset").and_then(|k| k.parse().ok()) {
                cfg.project.pitch_offset = p;
            }
            cfg.use_user_dict = !rest.iter().any(|a| a == "--no-dict");
            cfg.time_stretch = !rest.iter().any(|a| a == "--no-stretch");
            cfg.reopen_editor = rest.iter().any(|a| a == "--reopen");
            if rest.iter().any(|a| a == "--vocalshifter") {
                cfg.vs.enabled = true;
            }
            if let Some(d) = arg_value(rest, "--vslib") {
                cfg.vs.dll_path = PathBuf::from(d);
            }
            if let Some(v) = arg_value(rest, "--pitch-correction").and_then(|k| k.parse::<f32>().ok()) {
                cfg.vs.pitch_correction = v / 100.0;
            }
            if let Some(d) = arg_value(rest, "--work") {
                cfg.work_root = PathBuf::from(d);
            }
            if let Some(i) = arg_value(rest, "--inst") {
                cfg.mix.inst_path = PathBuf::from(i);
            }
            if let Some(v) = arg_value(rest, "--inst-db").and_then(|k| k.parse().ok()) {
                cfg.mix.inst_gain_db = v;
            }
            if let Some(v) = arg_value(rest, "--vocal-db").and_then(|k| k.parse().ok()) {
                cfg.mix.vocal_gain_db = v;
            }
            if let Some(v) = arg_value(rest, "--inst-offset-ms").and_then(|k| k.parse().ok()) {
                cfg.mix.inst_offset_ms = v;
            }
            let ctx = ctx::Ctx::console();
            let r = tune::run(&cfg, &ctx)?;
            println!("完了: {}", r.wav.display());
        }
        "mix" => {
            // a2sync mix <vocal.wav> <inst> <out.wav> [--inst-db X] [--vocal-db Y] [--inst-offset-ms Z]
            let vocal = PathBuf::from(rest.first().context("歌声 WAV を指定してください")?);
            let mut ms = mix::MixSettings { inst_path: PathBuf::from(rest.get(1).context("伴奏音源を指定してください")?), ..Default::default() };
            let out = PathBuf::from(rest.get(2).context("出力先を指定してください")?);
            if let Some(v) = arg_value(rest, "--inst-db").and_then(|k| k.parse().ok()) {
                ms.inst_gain_db = v;
            }
            if let Some(v) = arg_value(rest, "--vocal-db").and_then(|k| k.parse().ok()) {
                ms.vocal_gain_db = v;
            }
            if let Some(v) = arg_value(rest, "--inst-offset-ms").and_then(|k| k.parse().ok()) {
                ms.inst_offset_ms = v;
            }
            let r = mix::mix_files(&vocal, &ms, &out)?;
            println!("{} ({:.1} 秒, {} Hz, 減衰 {:.1} dB)", r.path.display(), r.duration_s, r.sample_rate, r.reduced_db);
        }
        "probe" => {
            let h = aiv2::editor::find_main_window().context("A.I.VOICE2 Editor が起動していません")?;
            let u = aiv2::uia::Uia::new()?;
            for e in u.snapshot(h)? {
                if !e.name.is_empty() || !e.value.is_empty() || e.ct == aiv2::uia::CT_BUTTON || e.ct == aiv2::uia::CT_EDIT {
                    println!("{e:?}");
                }
            }
        }
        "-h" | "--help" | "help" => print!("{HELP}"),
        _ => bail!("不明なコマンドです: {cmd}\n\n{HELP}"),
    }
    Ok(())
}

fn main() {
    aiv2::uia::set_dpi_aware();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        attach_console();
        if let Err(e) = cli(&args) {
            eprintln!("エラー: {e:#}");
            std::process::exit(1);
        }
        return;
    }
    if let Err(e) = gui::run() {
        eprintln!("GUI の起動に失敗しました: {e}");
    }
}
