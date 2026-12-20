//! A.I.VOICE2 Editor (2.15 系、Flutter 版) の自動操作

use super::uia::{self, Elem, Uia, CT_BUTTON, CT_EDIT, CT_TEXT};
use crate::ctx::Ctx;
use anyhow::{anyhow, bail, Context, Result};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use windows::Win32::Foundation::HWND;

const MAIN_CLASS: &str = "FLUTTER_RUNNER_WIN32_WINDOW";
const TITLE_PREFIX: &str = "A.I.VOICE2 Editor";
const VK_BACK: u16 = 0x08;
const VK_END: u16 = 0x23;
const VK_DOWN: u16 = 0x28;

pub struct Editor<'a> {
    uia: Uia,
    pub main: HWND,
    pub pid: u32,
    ctx: &'a Ctx,
}

/// 起動中のエディタのメインウィンドウ
pub fn find_main_window() -> Option<HWND> {
    uia::top_windows()
        .into_iter()
        .find(|h| uia::class_name(*h) == MAIN_CLASS && uia::window_text(*h).starts_with(TITLE_PREFIX))
}

fn sleep_ms(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn mtime(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).ok()?.modified().ok()
}

/// 通知ダイアログ（Flutter 内のモーダル）の本文
fn notice_text(elems: &[Elem]) -> Option<String> {
    let idx = elems.iter().position(|e| e.name == "通知")?;
    elems[idx + 1..]
        .iter()
        .take(6)
        .find(|e| e.ct == CT_TEXT && !e.name.is_empty() && !matches!(e.name.as_str(), "はい" | "いいえ" | "OK"))
        .map(|e| e.name.replace('\n', " "))
}

fn find_named<'e>(elems: &'e [Elem], name: &str) -> Option<&'e Elem> {
    elems.iter().find(|e| e.name == name)
}

fn find_prefix<'e>(elems: &'e [Elem], prefix: &str) -> Option<&'e Elem> {
    elems.iter().find(|e| e.name.starts_with(prefix))
}

impl<'a> Editor<'a> {
    fn wait_until<T>(&self, timeout: Duration, what: &str, mut f: impl FnMut() -> Result<Option<T>>) -> Result<T> {
        let start = Instant::now();
        loop {
            self.ctx.check_cancel()?;
            if let Some(v) = f()? {
                return Ok(v);
            }
            if start.elapsed() > timeout {
                bail!("タイムアウト: {what}");
            }
            sleep_ms(250);
        }
    }

    pub fn snapshot(&self) -> Result<Vec<Elem>> {
        self.uia.snapshot(self.main)
    }

    fn flutter_view(&self) -> Result<HWND> {
        uia::flutter_view(self.main).context("FLUTTERVIEW が見つかりません")
    }

    pub fn title(&self) -> String {
        uia::window_text(self.main)
    }

    /// 起動中のエディタを閉じる（未保存の変更がある場合は中止）
    pub fn close_running(ctx: &Ctx) -> Result<()> {
        let Some(h) = find_main_window() else { return Ok(()) };
        ctx.log("起動中の A.I.VOICE2 Editor を終了します");
        let uia = Uia::new()?;
        uia::post_close(h);
        let start = Instant::now();
        while uia::is_window(h) {
            ctx.check_cancel()?;
            if let Ok(el) = uia.snapshot(h) {
                if let Some(t) = notice_text(&el) {
                    if t.contains("保存しますか") {
                        if let Some(c) = find_named(&el, "キャンセル") {
                            let _ = c.do_default_action();
                        }
                        bail!("A.I.VOICE2 Editor に未保存の変更があります。エディタ側で保存して閉じてから、もう一度実行してください。");
                    }
                }
            }
            if start.elapsed() > Duration::from_secs(30) {
                bail!("A.I.VOICE2 Editor を終了できませんでした。手動で閉じてから再実行してください。");
            }
            sleep_ms(300);
        }
        // プロセス終了（設定ファイル書き込み）を少し待つ
        sleep_ms(1500);
        Ok(())
    }

    /// プロジェクトを指定してエディタを起動
    pub fn launch(exe: &Path, project: &Path, ctx: &'a Ctx) -> Result<Self> {
        if !exe.exists() {
            bail!("A.I.VOICE2 Editor が見つかりません: {}", exe.display());
        }
        ctx.log(&format!("A.I.VOICE2 Editor を起動します: {}", exe.display()));
        std::process::Command::new(exe)
            .arg(project)
            .current_dir(exe.parent().unwrap_or(Path::new(".")))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .context("エディタを起動できません")?;
        let uia = Uia::new()?;
        let fname = project.file_name().and_then(|f| f.to_str()).unwrap_or("").to_string();
        let start = Instant::now();
        let main = loop {
            ctx.check_cancel()?;
            if let Some(h) = find_main_window() {
                let t = uia::window_text(h);
                if t.contains(&fname) {
                    break h;
                }
                if let Ok(el) = uia.snapshot(h) {
                    if let Some(n) = notice_text(&el) {
                        if n.contains("失敗") {
                            bail!("エディタでプロジェクトを開けませんでした: {n}");
                        }
                    }
                }
            }
            if start.elapsed() > Duration::from_secs(180) {
                bail!("エディタの起動待ちがタイムアウトしました");
            }
            sleep_ms(500);
        };
        let pid = uia::window_pid(main);
        let ed = Self { uia, main, pid, ctx };
        // UI の構築を待つ
        ed.wait_until(Duration::from_secs(60), "エディタの画面表示", || {
            let el = ed.snapshot()?;
            Ok(find_named(&el, "一括書き出し").map(|_| ()))
        })?;
        sleep_ms(1000);
        ed.dismiss_info_notices()?;
        Ok(ed)
    }

    /// 起動直後のお知らせ等を閉じる（エラーは返す）
    fn dismiss_info_notices(&self) -> Result<()> {
        for _ in 0..5 {
            let el = self.snapshot()?;
            let Some(t) = notice_text(&el) else { return Ok(()) };
            if t.contains("失敗") || t.contains("破損") {
                bail!("エディタのエラー: {t}");
            }
            self.ctx.log(&format!("エディタの通知を閉じます: {t}"));
            let btn = ["はい", "OK", "閉じる"].iter().find_map(|n| find_named(&el, n));
            match btn {
                Some(b) => b.do_default_action()?,
                None => return Ok(()),
            }
            sleep_ms(700);
        }
        Ok(())
    }

    fn click_named(&self, name: &str) -> Result<()> {
        let el = self.snapshot()?;
        let e = find_named(&el, name).ok_or_else(|| anyhow!("「{name}」が見つかりません"))?;
        e.do_default_action()
    }

    fn menu(&self, top: &str, item_prefix: &str) -> Result<()> {
        self.click_named(top)?;
        let item = self.wait_until(Duration::from_secs(5), &format!("メニュー {top}"), || {
            let el = self.snapshot()?;
            Ok(find_prefix(&el, item_prefix).cloned())
        })?;
        item.do_default_action()?;
        Ok(())
    }

    /// 同じプロセスの標準ダイアログ (#32770)
    fn wait_dialog(&self, title: &str, timeout: Duration) -> Result<HWND> {
        self.wait_until(timeout, &format!("ダイアログ「{title}」"), || {
            Ok(uia::top_windows()
                .into_iter()
                .find(|h| uia::class_name(*h) == "#32770" && uia::window_text(*h) == title && uia::window_pid(*h) == self.pid))
        })
    }

    fn handle_discard_prompt(&self) -> Result<bool> {
        let el = self.snapshot()?;
        if let Some(t) = notice_text(&el) {
            if t.contains("保存しますか") {
                if let Some(b) = find_named(&el, "破棄") {
                    b.do_default_action()?;
                    sleep_ms(800);
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// プロジェクトを開く
    pub fn open(&self, project: &Path) -> Result<()> {
        self.dismiss_info_notices()?;
        self.menu("ファイル", "プロジェクトを開く")?;
        sleep_ms(600);
        self.handle_discard_prompt()?;
        let dlg = self.wait_dialog("開く", Duration::from_secs(15))?;
        sleep_ms(300);
        let el = self.uia.snapshot(dlg)?;
        let edit = el
            .iter()
            .find(|e| e.ct == CT_EDIT && e.aid == "1148")
            .or_else(|| el.iter().find(|e| e.ct == CT_EDIT && e.name.starts_with("ファイル名")))
            .context("ファイル名の入力欄が見つかりません")?;
        edit.set_value(&project.to_string_lossy())?;
        let ok = el
            .iter()
            .find(|e| e.ct == CT_BUTTON && e.aid == "1")
            .context("「開く」ボタンが見つかりません")?;
        ok.invoke()?;
        let fname = project.file_name().and_then(|f| f.to_str()).unwrap_or("").to_string();
        self.wait_until(Duration::from_secs(60), "プロジェクトの読み込み", || {
            let t = self.title();
            if t.contains(&fname) && !uia::top_windows().iter().any(|h| uia::window_text(*h) == "開く" && uia::window_pid(*h) == self.pid) {
                return Ok(Some(()));
            }
            let el = self.snapshot()?;
            if let Some(n) = notice_text(&el) {
                if n.contains("失敗") {
                    if let Some(b) = find_named(&el, "はい") {
                        let _ = b.do_default_action();
                    }
                    bail!("エディタでプロジェクトを開けませんでした: {n}");
                }
            }
            Ok(None)
        })?;
        sleep_ms(1200);
        Ok(())
    }

    /// 上書き保存
    pub fn save(&self, project: &Path) -> Result<()> {
        let before = mtime(project);
        self.menu("ファイル", "プロジェクトを保存")?;
        self.wait_until(Duration::from_secs(30), "プロジェクトの保存", || {
            let m = mtime(project);
            Ok(if m.is_some() && m != before && !self.title().ends_with('*') { Some(()) } else { None })
        })?;
        sleep_ms(500);
        Ok(())
    }

    /// 各テキストブロックの末尾に「。」を入力してエディタに解析させる。
    /// texts はプロジェクトに書いた（未解析の）テキスト。
    pub fn analyze_blocks(&self, texts: &[String]) -> Result<()> {
        let fv = self.flutter_view()?;
        let prev_fg = uia::foreground_window();
        self.ctx.log("テキスト解析のため、しばらくエディタを前面に表示します（操作しないでください）");
        for (i, text) in texts.iter().enumerate() {
            self.ctx.check_cancel()?;
            self.ctx.progress_sub(i as f32 / texts.len() as f32, &format!("テキスト解析 {}/{}", i + 1, texts.len()));
            let target = format!("{text}。");
            let mut done = false;
            let mut tries = 0;
            for attempt in 0..80 {
                let el = self.snapshot()?;
                let edits: Vec<&Elem> = el.iter().filter(|e| e.ct == CT_EDIT && e.name.is_empty()).collect();
                let Some(cand) = edits.iter().find(|e| e.value == *text) else {
                    // 画面外なので下へスクロール
                    let anchor = edits.iter().filter(|e| e.value.ends_with('。') || texts.contains(&e.value)).last();
                    if let Some(a) = anchor {
                        let (x, y) = a.center();
                        uia::post_wheel(fv, x, y, -120);
                    }
                    sleep_ms(350);
                    if attempt == 79 {
                        bail!("テキストブロック {} が見つかりません: {text}", i + 1);
                    }
                    continue;
                };
                tries += 1;
                if tries > 4 {
                    break;
                }
                if uia::foreground_window() != self.main {
                    uia::bring_to_front(self.main);
                }
                let before_count = edits.iter().filter(|e| e.value == target).count();
                cand.do_default_action()?;
                sleep_ms(300);
                // 行末へ移動して入力。折り返しで末尾でなかった場合は取り消して次の行へ。
                for _line in 0..12 {
                    uia::post_key(fv, VK_END);
                    sleep_ms(80);
                    uia::post_chars(fv, "。");
                    sleep_ms(400);
                    let el2 = self.snapshot()?;
                    let after: Vec<&Elem> = el2.iter().filter(|e| e.ct == CT_EDIT && e.name.is_empty()).collect();
                    if after.iter().filter(|e| e.value == target).count() > before_count {
                        done = true;
                        break;
                    }
                    let misplaced = after.iter().any(|e| {
                        e.value != target && e.value.chars().count() == text.chars().count() + 1 && e.value.replacen('。', "", 1) == *text
                    });
                    if !misplaced {
                        break; // 入力されていない（フォーカスが無い）
                    }
                    uia::post_key(fv, VK_BACK);
                    sleep_ms(250);
                    uia::post_key(fv, VK_DOWN);
                    sleep_ms(150);
                }
                if done {
                    break;
                }
            }
            if !done {
                bail!("テキストブロック {} に入力できませんでした（エディタが前面に出ていない可能性があります）: {text}", i + 1);
            }
        }
        sleep_ms(1500);
        if !prev_fg.0.is_null() && prev_fg != self.main {
            uia::bring_to_front(prev_fg);
        }
        Ok(())
    }

    /// 一括書き出し（テキストブロックごとに wav + lab）
    pub fn export_all(&self, dir: &Path, expected: usize) -> Result<Vec<(PathBuf, PathBuf)>> {
        std::fs::create_dir_all(dir)?;
        self.dismiss_info_notices()?;
        self.click_named("一括書き出し")?;
        let dlg = self.wait_dialog("フォルダーの選択", Duration::from_secs(20))?;
        sleep_ms(300);
        let el = self.uia.snapshot(dlg)?;
        let edit = el
            .iter()
            .find(|e| e.ct == CT_EDIT && e.aid == "1152")
            .or_else(|| el.iter().find(|e| e.ct == CT_EDIT && e.name.starts_with("フォルダー")))
            .context("フォルダー入力欄が見つかりません")?;
        edit.set_value(&dir.to_string_lossy())?;
        el.iter()
            .find(|e| e.ct == CT_BUTTON && e.aid == "1")
            .context("「フォルダーの選択」ボタンが見つかりません")?
            .invoke()?;
        let timeout = Duration::from_secs(120 + expected as u64 * 10);
        let mut last_sizes: Vec<u64> = Vec::new();
        let mut stable_since = Instant::now();
        let files = self.wait_until(timeout, "音声の書き出し", || {
            let (wavs, labs) = list_exports(dir);
            let el = self.snapshot()?;
            if let Some(n) = notice_text(&el) {
                if n.contains("失敗") || n.contains("エラー") {
                    bail!("書き出しに失敗しました: {n}");
                }
            }
            if wavs.len() >= expected && labs.len() >= expected {
                let sizes: Vec<u64> = wavs.iter().chain(labs.iter()).map(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)).collect();
                if sizes != last_sizes {
                    last_sizes = sizes;
                    stable_since = Instant::now();
                } else if stable_since.elapsed() > Duration::from_millis(1500) {
                    return Ok(Some(wavs.into_iter().zip(labs).collect::<Vec<_>>()));
                }
            }
            Ok(None)
        })?;
        sleep_ms(500);
        self.dismiss_info_notices().ok();
        Ok(files)
    }

    /// エディタを閉じる（未保存の確認は破棄）
    pub fn close(&self) -> Result<()> {
        uia::post_close(self.main);
        let start = Instant::now();
        while uia::is_window(self.main) {
            let _ = self.handle_discard_prompt();
            if start.elapsed() > Duration::from_secs(30) {
                bail!("エディタを閉じられませんでした");
            }
            sleep_ms(300);
        }
        sleep_ms(1500);
        Ok(())
    }
}

/// 書き出しフォルダの wav / lab を先頭番号順で
pub fn list_exports(dir: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut wavs = Vec::new();
    let mut labs = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            match p.extension().and_then(|x| x.to_str()).map(|s| s.to_ascii_lowercase()).as_deref() {
                Some("wav") => wavs.push(p),
                Some("lab") => labs.push(p),
                _ => {}
            }
        }
    }
    let key = |p: &PathBuf| -> (u64, String) {
        let name = p.file_name().and_then(|f| f.to_str()).unwrap_or("").to_string();
        let num: String = name.chars().take_while(|c| c.is_ascii_digit()).collect();
        (num.parse().unwrap_or(u64::MAX), name)
    };
    wavs.sort_by_key(key);
    labs.sort_by_key(key);
    (wavs, labs)
}
