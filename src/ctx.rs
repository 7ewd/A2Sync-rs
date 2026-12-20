//! 実行コンテキスト（ログ・進捗・中断）

use anyhow::{bail, Result};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub type LogSink = Arc<dyn Fn(&str) + Send + Sync>;
pub type ProgressSink = Arc<dyn Fn(f32, &str) + Send + Sync>;

pub struct Ctx {
    log_sink: LogSink,
    progress_sink: ProgressSink,
    pub cancel: Arc<AtomicBool>,
    /// 現在のステージの進捗範囲 (開始, 幅)
    stage: Mutex<(f32, f32, String)>,
    log_file: Mutex<Option<std::fs::File>>,
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

impl Ctx {
    pub fn new(log_sink: LogSink, progress_sink: ProgressSink, cancel: Arc<AtomicBool>) -> Self {
        let log_path = exe_dir().join("a2sync.log");
        let log_file = std::fs::OpenOptions::new().create(true).append(true).open(log_path).ok();
        Self { log_sink, progress_sink, cancel, stage: Mutex::new((0.0, 0.0, String::new())), log_file: Mutex::new(log_file) }
    }

    pub fn console() -> Self {
        Self::new(
            Arc::new(|s: &str| println!("{s}")),
            Arc::new(|p: f32, s: &str| println!("[{:5.1}%] {s}", p * 100.0)),
            Arc::new(AtomicBool::new(false)),
        )
    }

    pub fn log(&self, msg: &str) {
        (self.log_sink)(msg);
        if let Ok(mut f) = self.log_file.lock() {
            if let Some(f) = f.as_mut() {
                let _ = writeln!(f, "{msg}");
            }
        }
    }

    pub fn check_cancel(&self) -> Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            bail!("中断しました");
        }
        Ok(())
    }

    /// ステージ開始（全体進捗の start から width 分）
    pub fn stage(&self, start: f32, width: f32, label: &str) {
        *self.stage.lock().unwrap() = (start, width, label.to_string());
        self.log(&format!("■ {label}"));
        (self.progress_sink)(start, label);
    }

    /// ステージ内の進捗 (0..1)
    pub fn progress_sub(&self, frac: f32, detail: &str) {
        let (s, w, label) = self.stage.lock().unwrap().clone();
        (self.progress_sink)(s + w * frac.clamp(0.0, 1.0), &format!("{label}: {detail}"));
    }
}
