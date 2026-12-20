//! GUI（egui）。Apple の HIG に沿ったライト／ダークテーマ。

mod theme;
mod widgets;

use crate::aiv2::{self, CharacterPreset};
use crate::backup;
use crate::ctx::{exe_dir, Ctx};
use crate::mix::{self, MixReport, INST_EXTENSIONS};
use crate::phrase::{self, Phrase, ProjectSettings};
use crate::tune::{self, RunConfig, RunResult};
use eframe::egui::{self, vec2, Align, CornerRadius, Frame, Layout, Margin, RichText, Sense};
use egui_extras::{Column, TableBuilder};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use theme::{bold, regular, size, Accent, Palette, ThemeMode};
use widgets as w;

const SEQ_EXTENSIONS: &[&str] = crate::sequence::EXTENSIONS;
const GITHUB_URL: &str = "https://github.com/7ewd";
const X_URL: &str = "https://x.com/_7ewd_";
static ICON_PNG: &[u8] = include_bytes!("../../assets/icon.png");

enum Msg {
    Log(String),
    Progress(f32, String),
    Done(Result<RunResult, String>),
}

struct Running {
    rx: Receiver<Msg>,
    cancel: Arc<AtomicBool>,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    #[serde(flatten)]
    run: RunConfig,
    theme: ThemeMode,
    accent: Accent,
    show_sidebar: bool,
}

impl Default for Saved {
    fn default() -> Self {
        Self { run: RunConfig::default(), theme: ThemeMode::System, accent: Accent::Pink, show_sidebar: true }
    }
}

#[derive(Default, Clone)]
struct SeqSummary {
    notes: usize,
    phrases: usize,
    moras: usize,
    duration: f64,
    track_count: usize,
    track_name: String,
}

pub struct App {
    cfg: RunConfig,
    theme: ThemeMode,
    accent: Accent,
    show_sidebar: bool,
    applied: Option<Palette>,
    presets: Vec<CharacterPreset>,
    preset_err: Option<String>,
    phrases: Vec<Phrase>,
    summary: Option<SeqSummary>,
    convert_err: Option<String>,
    running: Option<Running>,
    mixing: Option<Receiver<Result<(MixReport, PathBuf), String>>>,
    logs: Vec<String>,
    progress: (f32, String),
    result: Option<RunResult>,
    run_error: Option<String>,
    notice: Option<String>,
    expanded: HashSet<usize>,
    show_about: bool,
    show_settings: bool,
    icon: Option<egui::TextureHandle>,
    usage: Option<Vec<(PathBuf, u64)>>,
    /// 削除の確認（None = すべて）
    confirm_delete: Option<Option<PathBuf>>,
    vs_status: Option<(PathBuf, Result<i32, String>)>,
    show_log: bool,
    editor_version: Option<String>,
}

fn settings_path() -> PathBuf {
    exe_dir().join("a2sync_settings.json")
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default()
}

fn ext_of(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

fn open_with_default(p: &Path) {
    let _ = std::process::Command::new("explorer").arg(p).spawn();
}

fn decode_icon() -> Option<(u32, u32, Vec<u8>)> {
    let img = image::load_from_memory(ICON_PNG).ok()?.to_rgba8();
    Some((img.width(), img.height(), img.into_raw()))
}

/// ウィンドウのアイコン
fn app_icon() -> egui::IconData {
    match decode_icon() {
        Some((width, height, rgba)) => egui::IconData { rgba, width, height },
        None => egui::IconData::default(),
    }
}

fn load_icon_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let (w, h, rgba) = decode_icon()?;
    let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
    Some(ctx.load_texture("app-icon", img, egui::TextureOptions::LINEAR))
}

fn open_url(url: &str) {
    let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
}

fn dir_size(p: &Path) -> u64 {
    let mut total = 0;
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => total += dir_size(&e.path()),
                Ok(t) if t.is_file() => total += e.metadata().map(|m| m.len()).unwrap_or(0),
                _ => {}
            }
        }
    }
    total
}

fn fmt_bytes(b: u64) -> String {
    let f = b as f64;
    if f >= 1024.0 * 1024.0 * 1024.0 {
        format!("{:.2} GB", f / 1024.0 / 1024.0 / 1024.0)
    } else if f >= 1024.0 * 1024.0 {
        format!("{:.1} MB", f / 1024.0 / 1024.0)
    } else if f >= 1024.0 {
        format!("{:.0} KB", f / 1024.0)
    } else {
        format!("{b} B")
    }
}

/// 作業フォルダ内の Temp_* フォルダとその容量
fn scan_work(root: &Path) -> Vec<(PathBuf, u64)> {
    let mut v: Vec<(PathBuf, u64)> = std::fs::read_dir(root)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false) && e.file_name().to_string_lossy().starts_with("Temp_"))
                .map(|e| {
                    let p = e.path();
                    let size = dir_size(&p);
                    (p, size)
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::setup_fonts(&cc.egui_ctx);
        let saved: Saved = std::fs::read(settings_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut cfg = saved.run;
        if !cfg.editor_exe.exists() {
            cfg.editor_exe = aiv2::detect_editor_exe();
        }
        let (presets, preset_err) = match aiv2::load_presets() {
            Ok(p) => (p, None),
            Err(e) => (Vec::new(), Some(format!("{e:#}"))),
        };
        if cfg.character.is_empty() || !presets.iter().any(|p| p.name == cfg.character) {
            if let Some(p) = presets.first() {
                cfg.character = p.name.clone();
            }
        }
        let mut app = Self {
            cfg,
            theme: saved.theme,
            accent: saved.accent,
            show_sidebar: saved.show_sidebar,
            applied: None,
            presets,
            preset_err,
            phrases: Vec::new(),
            summary: None,
            convert_err: None,
            running: None,
            mixing: None,
            logs: Vec::new(),
            progress: (0.0, String::new()),
            result: None,
            run_error: None,
            notice: None,
            expanded: HashSet::new(),
            show_about: false,
            show_settings: false,
            icon: load_icon_texture(&cc.egui_ctx),
            usage: None,
            confirm_delete: None,
            vs_status: None,
            show_log: false,
            editor_version: aiv2::editor_version(),
        };
        // 前回の異常終了で残ったバックアップを戻す（エディタが閉じている場合のみ）
        if !backup::pending().is_empty() && aiv2::editor::find_main_window().is_none() {
            let c = Ctx::new(Arc::new(|_s: &str| {}), Arc::new(|_, _: &str| {}), Arc::new(AtomicBool::new(false)));
            backup::recover_all(&c);
            app.logs.push("前回の実行で一時変更したファイルを元に戻しました".into());
        }
        if app.cfg.sequence_path.exists() {
            app.convert();
        }
        // 確認用: 環境変数 A2SYNC_OPEN=settings / about で起動時にウィンドウを開く
        match std::env::var("A2SYNC_OPEN").as_deref() {
            Ok("settings") => app.show_settings = true,
            Ok("about") => app.show_about = true,
            _ => {}
        }
        app
    }

    fn save_settings(&self) {
        let s = Saved { run: self.cfg.clone(), theme: self.theme, accent: self.accent, show_sidebar: self.show_sidebar };
        if let Ok(b) = serde_json::to_vec_pretty(&s) {
            let _ = std::fs::write(settings_path(), b);
        }
    }

    fn busy(&self) -> bool {
        self.running.is_some()
    }

    fn convert(&mut self) {
        self.convert_err = None;
        self.cfg.project.clamp();
        match tune::convert(&self.cfg.sequence_path, self.cfg.track, &self.cfg.project) {
            Ok((seq, ph)) => {
                self.summary = Some(SeqSummary {
                    notes: seq.notes.len(),
                    phrases: ph.len(),
                    moras: ph.iter().map(|p| p.moras.len()).sum(),
                    duration: ph.last().map(|p| p.end_s()).unwrap_or(0.0),
                    track_count: seq.track_count,
                    track_name: seq.track_names.get(self.cfg.track.saturating_sub(1)).cloned().unwrap_or_default(),
                });
                self.phrases = ph;
            }
            Err(e) => {
                self.phrases.clear();
                self.summary = None;
                self.convert_err = Some(format!("{e:#}"));
            }
        }
        self.save_settings();
    }

    fn pick_sequence(&mut self) {
        if let Some(p) = rfd::FileDialog::new().add_filter("歌唱シーケンス", SEQ_EXTENSIONS).pick_file() {
            self.set_sequence(p);
        }
    }

    fn set_sequence(&mut self, p: PathBuf) {
        self.cfg.sequence_path = p;
        self.result = None;
        self.run_error = None;
        self.expanded.clear();
        self.convert();
    }

    fn pick_inst(&mut self) {
        if let Some(p) = rfd::FileDialog::new().add_filter("伴奏音源", INST_EXTENSIONS).pick_file() {
            self.cfg.mix.inst_path = p;
            self.save_settings();
        }
    }

    fn start(&mut self, ctx: &egui::Context) {
        self.cfg.project.clamp();
        self.save_settings();
        self.logs.clear();
        self.result = None;
        self.run_error = None;
        self.notice = None;
        self.progress = (0.0, "準備中".into());
        let (tx, rx) = channel::<Msg>();
        let cancel = Arc::new(AtomicBool::new(false));
        let cfg = self.cfg.clone();
        let c2 = cancel.clone();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let (tx_log, tx_prog) = (tx.clone(), tx.clone());
            let (r1, r2) = (repaint.clone(), repaint.clone());
            let c = Ctx::new(
                Arc::new(move |s: &str| {
                    let _ = tx_log.send(Msg::Log(s.to_string()));
                    r1.request_repaint();
                }),
                Arc::new(move |p: f32, s: &str| {
                    let _ = tx_prog.send(Msg::Progress(p, s.to_string()));
                    r2.request_repaint();
                }),
                c2,
            );
            aiv2::uia::init_com();
            let r = tune::run(&cfg, &c).map_err(|e| format!("{e:#}"));
            if let Err(e) = &r {
                c.log(&format!("エラー: {e}"));
            }
            let _ = tx.send(Msg::Done(r));
            repaint.request_repaint();
        });
        self.running = Some(Running { rx, cancel });
    }

    /// 歌声 WAV と伴奏だけを重ね直す（エディタは使わない）
    fn remix(&mut self, ctx: &egui::Context) {
        let Some(res) = &self.result else { return };
        let main = res.wav.clone();
        let vocal = if res.mixed {
            res.vocal_wav.clone()
        } else {
            let stem = main.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let v = main.with_file_name(format!("{stem}_vocal.wav"));
            if std::fs::copy(&main, &v).is_err() {
                self.run_error = Some("歌声 WAV をコピーできませんでした".into());
                return;
            }
            v
        };
        let ms = self.cfg.mix.clone();
        let (tx, rx) = channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let r = mix::mix_files(&vocal, &ms, &main).map(|r| (r, vocal)).map_err(|e| format!("{e:#}"));
            let _ = tx.send(r);
            repaint.request_repaint();
        });
        self.mixing = Some(rx);
        self.save_settings();
    }

    fn poll(&mut self) {
        let mut done = None;
        if let Some(r) = &self.running {
            while let Ok(m) = r.rx.try_recv() {
                match m {
                    Msg::Log(s) => self.logs.push(s),
                    Msg::Progress(p, s) => self.progress = (p, s),
                    Msg::Done(res) => done = Some(res),
                }
            }
        }
        if let Some(res) = done {
            self.running = None;
            match res {
                Ok(r) => {
                    self.progress = (1.0, "完了しました".into());
                    self.result = Some(r);
                    self.usage = None;
                }
                Err(e) => {
                    self.progress = (0.0, String::new());
                    self.run_error = Some(e);
                }
            }
        }
        if let Some(rx) = &self.mixing {
            if let Ok(r) = rx.try_recv() {
                self.mixing = None;
                match r {
                    Ok((rep, vocal)) => {
                        if let Some(res) = &mut self.result {
                            res.mixed = true;
                            res.vocal_wav = vocal;
                            res.wav = rep.path.clone();
                        }
                        let mut msg = format!("伴奏とミックスしました（{:.1} 秒）", rep.duration_s);
                        if rep.reduced_db > 0.05 {
                            msg.push_str(&format!("。音割れ防止のため {:.1} dB 下げました", rep.reduced_db));
                        }
                        self.notice = Some(msg);
                    }
                    Err(e) => self.run_error = Some(format!("ミックスに失敗しました: {e}")),
                }
            }
        }
    }

    // ───────────────────────── メニューバー ─────────────────────────
    fn menu_bar(&mut self, ctx: &egui::Context, p: &Palette) {
        egui::TopBottomPanel::top("menubar")
            .frame(Frame::new().fill(p.sidebar).inner_margin(Margin::symmetric(8, 3)))
            .show_separator_line(false)
            .show(ctx, |ui| {
                egui::menu::bar(ui, |ui| {
                    let busy = self.busy();
                    ui.menu_button("ファイル", |ui| {
                        if ui.add_enabled(!busy, egui::Button::new("歌唱ファイルを開く…")).clicked() {
                            ui.close_menu();
                            self.pick_sequence();
                        }
                        if ui.add_enabled(!busy, egui::Button::new("伴奏音源を選ぶ…")).clicked() {
                            ui.close_menu();
                            self.pick_inst();
                        }
                        if let Some(r) = &self.result {
                            if ui.button("出力フォルダを開く").clicked() {
                                ui.close_menu();
                                if let Some(d) = r.wav.parent() {
                                    open_with_default(d);
                                }
                            }
                        }
                        ui.separator();
                        if ui.button("環境設定…").clicked() {
                            ui.close_menu();
                            self.show_settings = true;
                        }
                        if ui.add_enabled(!busy, egui::Button::new("設定を初期値に戻す")).clicked() {
                            ui.close_menu();
                            self.cfg.project = ProjectSettings::default();
                            self.cfg.iterations = RunConfig::default().iterations;
                            self.cfg.mix = mix::MixSettings { inst_path: self.cfg.mix.inst_path.clone(), ..Default::default() };
                            self.convert();
                        }
                        ui.separator();
                        if ui.button("終了").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                    ui.menu_button("表示", |ui| {
                        for m in [ThemeMode::Light, ThemeMode::Dark, ThemeMode::System] {
                            if ui.radio(self.theme == m, format!("{}テーマ", m.label())).clicked() {
                                self.theme = m;
                                self.save_settings();
                                ui.close_menu();
                            }
                        }
                        ui.separator();
                        ui.menu_button("アクセントカラー", |ui| {
                            for a in Accent::ALL {
                                let col = theme::palette(p.dark, a).accent;
                                if ui.radio(self.accent == a, RichText::new(format!("● {}", a.label())).color(col)).clicked() {
                                    self.accent = a;
                                    self.save_settings();
                                    ui.close_menu();
                                }
                            }
                        });
                        ui.separator();
                        let label = if self.show_sidebar { "サイドバーを隠す" } else { "サイドバーを表示" };
                        if ui.button(label).clicked() {
                            self.show_sidebar = !self.show_sidebar;
                            self.save_settings();
                            ui.close_menu();
                        }
                        let label = if self.show_log { "ログを隠す" } else { "ログを表示" };
                        if ui.button(label).clicked() {
                            self.show_log = !self.show_log;
                            ui.close_menu();
                        }
                    });
                    ui.menu_button("実行", |ui| {
                        if ui.add_enabled(!busy && self.cfg.sequence_path.exists(), egui::Button::new("変換")).clicked() {
                            ui.close_menu();
                            self.convert();
                        }
                        if ui.add_enabled(self.can_start(), egui::Button::new("開始")).clicked() {
                            ui.close_menu();
                            self.start(ctx);
                        }
                        if ui.add_enabled(busy, egui::Button::new("中止")).clicked() {
                            ui.close_menu();
                            if let Some(r) = &self.running {
                                r.cancel.store(true, Ordering::Relaxed);
                            }
                        }
                    });
                    ui.menu_button("ヘルプ", |ui| {
                        if ui.button("A2Sync について").clicked() {
                            ui.close_menu();
                            self.show_about = true;
                        }
                        ui.separator();
                        if ui.button("作者の GitHub（@7ewd）").clicked() {
                            ui.close_menu();
                            open_url(GITHUB_URL);
                        }
                        if ui.button("作者の X（@_7ewd_）").clicked() {
                            ui.close_menu();
                            open_url(X_URL);
                        }
                    });
                });
            });
    }

    fn can_start(&self) -> bool {
        !self.busy() && !self.phrases.is_empty() && !self.cfg.character.is_empty()
    }

    // ───────────────────────── ツールバー ─────────────────────────
    fn toolbar(&mut self, ctx: &egui::Context, p: &Palette) {
        egui::TopBottomPanel::top("toolbar")
            .frame(Frame::new().fill(p.bg).inner_margin(Margin { left: 16, right: 16, top: 10, bottom: 8 }))
            .show_separator_line(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    w::app_mark(ui, p, self.icon.as_ref(), 34.0);
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(RichText::new("A2Sync").font(bold(18.0)).color(p.label));
                        let sub = if self.cfg.sequence_path.as_os_str().is_empty() {
                            "A.I.VOICE2 に歌ってもらおう".to_string()
                        } else {
                            w::middle_ellipsis(&file_name(&self.cfg.sequence_path), 40)
                        };
                        ui.label(RichText::new(sub).font(regular(size::CAPTION)).color(p.label2));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.busy() {
                            if w::button_destructive(ui, p, "■ 中止").clicked() {
                                if let Some(r) = &self.running {
                                    r.cancel.store(true, Ordering::Relaxed);
                                }
                            }
                        } else if w::button_primary(ui, p, "▶ 開始", self.can_start())
                            .on_hover_text("A.I.VOICE2 Editor を自動で操作して、調声と書き出しをします")
                            .clicked()
                        {
                            self.start(ctx);
                        }
                        let can_convert = !self.busy() && self.cfg.sequence_path.exists();
                        let settings_clicked = w::button_gray(ui, p, "設定", true).on_hover_text("作業フォルダ・エディタ・VocalShifter ライブラリの設定").clicked();
                        if settings_clicked {
                            self.show_settings = true;
                        }
                        if w::button_tinted(ui, p, "変換", can_convert).on_hover_text("歌唱ファイルを読み込み直してフレーズに分けます").clicked() {
                            self.convert();
                        }
                        ui.add_space(14.0);
                        // アクセントカラー
                        let acc = ui
                            .add(egui::Label::new(RichText::new("●").font(bold(18.0)).color(p.accent)).sense(Sense::click()))
                            .on_hover_text("アクセントカラー");
                        if acc.hovered() {
                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        let pop_id = ui.make_persistent_id("accent_popup");
                        if acc.clicked() {
                            ui.memory_mut(|m| m.toggle_popup(pop_id));
                        }
                        egui::popup::popup_below_widget(ui, pop_id, &acc, egui::PopupCloseBehavior::CloseOnClick, |ui| {
                            ui.set_min_width(150.0);
                            for a in Accent::ALL {
                                let col = theme::palette(p.dark, a).accent;
                                let txt = RichText::new(format!("●  {}", a.label())).color(if self.accent == a { col } else { p.label });
                                if ui.selectable_label(self.accent == a, txt).clicked() {
                                    self.accent = a;
                                    self.save_settings();
                                }
                            }
                        });
                        ui.add_space(6.0);
                        let mut t = self.theme;
                        if w::segmented(ui, p, "theme", &mut t, &[(ThemeMode::Light, "ライト"), (ThemeMode::Dark, "ダーク"), (ThemeMode::System, "自動")], 62.0) {
                            self.theme = t;
                            self.save_settings();
                        }
                    });
                });
                // 進捗
                if self.busy() || self.progress.0 > 0.0 {
                    ui.add_space(8.0);
                    w::progress(ui, p, self.progress.0, 6.0);
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        if self.busy() {
                            ui.add(egui::Spinner::new().size(12.0).color(p.accent));
                        }
                        ui.label(RichText::new(&self.progress.1).font(regular(size::CAPTION)).color(p.label2));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(format!("{:.0}%", self.progress.0 * 100.0)).font(regular(size::CAPTION)).color(p.label2));
                        });
                    });
                }
            });
    }

    // ───────────────────────── サイドバー ─────────────────────────
    fn sidebar(&mut self, ctx: &egui::Context, p: &Palette, files_hovered: bool) {
        let busy = self.busy();
        egui::SidePanel::left("sidebar")
            .resizable(false)
            .exact_width(352.0)
            .frame(Frame::new().fill(p.sidebar).inner_margin(Margin { left: 14, right: 10, top: 10, bottom: 10 }))
            .show_separator_line(false)
            .show_animated(ctx, self.show_sidebar, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_width(ui.available_width() - 6.0);
                    ui.add_enabled_ui(!busy, |ui| {
                        self.sidebar_contents(ui, p, files_hovered);
                    });
                });
            });
    }

    fn sidebar_contents(&mut self, ui: &mut egui::Ui, p: &Palette, files_hovered: bool) {
        let mut reconvert = false;

        // 歌唱ファイル
        w::section(ui, p, "歌唱ファイル", |ui| {
            let (title, sub) = if self.cfg.sequence_path.as_os_str().is_empty() {
                ("歌唱ファイルを選ぶ".to_string(), ".ust .vsqx .musicxml .svp（ドロップでもOK）".to_string())
            } else {
                (
                    w::middle_ellipsis(&file_name(&self.cfg.sequence_path), 26),
                    w::middle_ellipsis(&self.cfg.sequence_path.parent().map(|d| d.display().to_string()).unwrap_or_default(), 38),
                )
            };
            if w::drop_zone(ui, p, "♪", &title, &sub, files_hovered, 64.0).clicked() {
                self.pick_sequence();
            }
            ui.add_space(4.0);
            w::row(ui, p, "トラック", "読み込むトラック（パート）の番号", |ui| {
                let mut t = self.cfg.track as f64;
                if w::stepper(ui, &mut t, 1.0..=999.0, 0.05, 0, "") {
                    self.cfg.track = t as usize;
                    reconvert = true;
                }
                if let Some(s) = &self.summary {
                    ui.label(RichText::new(format!("{} / {}", w::middle_ellipsis(&s.track_name, 12), s.track_count)).font(regular(size::CAPTION)).color(p.label2));
                }
            });
        });

        // 伴奏音源
        w::section(ui, p, "伴奏音源（オケ）", |ui| {
            let has = self.cfg.mix.enabled();
            let (title, sub) = if has {
                (
                    w::middle_ellipsis(&file_name(&self.cfg.mix.inst_path), 26),
                    if self.cfg.mix.inst_path.exists() { "伴奏と歌声を 1 本の WAV にまとめます".to_string() } else { "ファイルが見つかりません".to_string() },
                )
            } else {
                ("伴奏音源を選ぶ（任意）".to_string(), "wav mp3 flac ogg m4a — 選ぶと完成版を 1 本で出力".to_string())
            };
            if w::drop_zone(ui, p, "♫", &title, &sub, false, 64.0).clicked() {
                self.pick_inst();
            }
            if has {
                ui.add_space(4.0);
                w::row(ui, p, "伴奏の音量", "", |ui| {
                    ui.spacing_mut().slider_width = 110.0;
                    ui.add(egui::Slider::new(&mut self.cfg.mix.inst_gain_db, -30.0..=6.0).step_by(0.5).suffix(" dB"));
                });
                w::divider(ui, p);
                w::row(ui, p, "歌声の音量", "", |ui| {
                    ui.spacing_mut().slider_width = 110.0;
                    ui.add(egui::Slider::new(&mut self.cfg.mix.vocal_gain_db, -12.0..=12.0).step_by(0.5).suffix(" dB"));
                });
                w::divider(ui, p);
                w::row(ui, p, "伴奏のずれ", "伴奏を後ろへずらす量（ミリ秒）。歌が早いときはマイナスに", |ui| {
                    let mut v = self.cfg.mix.inst_offset_ms as f64;
                    if w::stepper(ui, &mut v, -10000.0..=10000.0, 1.0, 0, " ms") {
                        self.cfg.mix.inst_offset_ms = v as f32;
                    }
                });
                ui.horizontal(|ui| {
                    if w::button_plain(ui, p, "伴奏を外す").clicked() {
                        self.cfg.mix.inst_path = PathBuf::new();
                        self.save_settings();
                    }
                });
            }
        });

        // キャラクター
        w::section(ui, p, "キャラクター", |ui| {
            let selected = if self.cfg.character.is_empty() { "キャラクターを選んでください".to_string() } else { self.cfg.character.clone() };
            egui::ComboBox::from_id_salt("chara").selected_text(selected).width(ui.available_width()).height(320.0).show_ui(ui, |ui| {
                for pr in &self.presets {
                    ui.selectable_value(&mut self.cfg.character, pr.name.clone(), &pr.name);
                }
            });
            if let Some(e) = &self.preset_err {
                ui.label(RichText::new(format!("プリセットを読めません: {e}")).color(p.danger_text));
            }
            if let Some(pr) = self.presets.iter().find(|x| x.name == self.cfg.character) {
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    w::chip(ui, p, &format!("音量 {:.2}", pr.volume));
                    w::chip(ui, p, &format!("抑揚 {:.2}", pr.emph));
                    for (id, v) in pr.styles.iter().filter(|s| s.1 != 0.0) {
                        w::chip(ui, p, &format!("{id} {v:.2}"));
                    }
                });
            }
            ui.add_space(2.0);
            w::switch_row(ui, p, "抑揚を 0 にする", "イントネーションを平らにして音程を合わせやすくします", &mut self.cfg.project.emph_force_0);
        });

        // 目標話速
        let ps = &mut self.cfg.project;
        w::section(ui, p, "目標話速", |ui| {
            for (i, (label, hint, v)) in [
                ("先頭", "ノート先頭のモーラ。滑舌やスピード感に関わります（既定 1.5）", &mut ps.target_head),
                ("中間", "長音部分の末尾以外（既定 0.5）", &mut ps.target_middle),
                ("末尾", "長音部分の末尾（既定 1.0）", &mut ps.target_tail),
            ]
            .into_iter()
            .enumerate()
            {
                if i > 0 {
                    w::divider(ui, p);
                }
                w::row(ui, p, label, hint, |ui| {
                    reconvert |= w::stepper(ui, v, 0.5..=4.0, 0.01, 2, " 倍");
                });
            }
            w::divider(ui, p);
            w::switch_row(ui, p, "先頭の話速を固定", "ノート先頭のモーラは常に「先頭」の値にします", &mut ps.force_target_head);
        });

        // フレーズ分割
        w::section(ui, p, "フレーズ分割", |ui| {
            let rows: [(&str, &str, &mut f64, std::ops::RangeInclusive<f64>, &str); 5] = [
                ("長音を増やす基準倍数", "大きいほど長音（ー）が減り、小さいほど増えます（既定 2.0）", &mut ps.allow_target_multi, 1.5..=3.0, " 倍"),
                ("休符前の音を伸ばす", "声の余韻の分、フレーズ末尾を伸ばします（既定 0.08 秒）", &mut ps.additional_time_for_exhaled_breath, 0.0..=1.0, " 秒"),
                ("促音前の音を伸ばす", "余韻の分、促音の前を伸ばします（既定 0.01 秒）", &mut ps.additional_time_for_exhaled_breath_consonant, 0.0..=1.0, " 秒"),
                ("短い休符をスキップ", "これより短い休符は無かったことにします（既定 0.08 秒）", &mut ps.skip_short_rest_line, 0.0..=1.0, " 秒"),
                ("短い休符を「っ」に", "これより短い休符は促音に置き換えます（既定 0.15 秒）", &mut ps.consonant_line, 0.0..=5.0, " 秒"),
            ];
            for (i, (label, hint, v, range, suffix)) in rows.into_iter().enumerate() {
                if i > 0 {
                    w::divider(ui, p);
                }
                w::row(ui, p, label, hint, |ui| {
                    reconvert |= w::stepper(ui, v, range, 0.005, 2, suffix);
                });
            }
        });

        // 音程・調声
        w::section(ui, p, "音程と調声", |ui| {
            w::row(ui, p, "音高オフセット", "キャラクターの声域に合わせて全体を移調します", |ui| {
                let mut v = ps.pitch_offset as f64;
                if w::stepper(ui, &mut v, -48.0..=48.0, 0.05, 0, " 半音") {
                    ps.pitch_offset = v as i32;
                    reconvert = true;
                }
            });
            w::divider(ui, p);
            w::row(ui, p, "補正回数", "書き出し→測定→補正を繰り返す回数（書き出しは回数＋1 回）", |ui| {
                let mut v = self.cfg.iterations as f64;
                if w::stepper(ui, &mut v, 0.0..=8.0, 0.05, 0, " 回") {
                    self.cfg.iterations = v as u32;
                }
            });
        });

        // オプション
        w::section(ui, p, "オプション", |ui| {
            w::switch_row(ui, p, "辞書で読みを固定", "歌詞どおりに読ませるため、実行中だけユーザー辞書に登録します（終了後に元へ戻します）", &mut self.cfg.use_user_dict);
            w::divider(ui, p);
            w::switch_row(ui, p, "タイミングをノートに合わせる", "最後にタイムストレッチで母音の頭をノート位置へ揃えます", &mut self.cfg.time_stretch);
            w::divider(ui, p);
            w::switch_row(ui, p, "完了後にエディタで開く", "", &mut self.cfg.reopen_editor);
            w::divider(ui, p);
            w::switch_row(ui, p, "作業ファイルを残す", "", &mut self.cfg.keep_work_files);
        });

        // VocalShifter
        w::section(ui, p, "VocalShifter", |ui| {
            w::switch_row(ui, p, "VocalShifter プロジェクトを作る", "タイミングとピッチを補正した .vshp を出力します（VocalShifter で続きの手直しができます）", &mut self.cfg.vs.enabled);
            if self.cfg.vs.enabled {
                w::divider(ui, p);
                w::switch_row(ui, p, "VocalShifter の音声を使う", "完成版の WAV を VocalShifter で書き出した音声にします", &mut self.cfg.vs.use_render);
                w::divider(ui, p);
                w::row(ui, p, "ピッチ補正", "ノートの音高へ寄せる強さ。100% で完全に合わせます（機械的になりやすい）", |ui| {
                    ui.spacing_mut().slider_width = 130.0;
                    let mut v = self.cfg.vs.pitch_correction * 100.0;
                    if ui.add(egui::Slider::new(&mut v, 0.0..=100.0).step_by(5.0).suffix(" %")).changed() {
                        self.cfg.vs.pitch_correction = v / 100.0;
                    }
                });
                ui.add_space(2.0);
                match crate::vslib::find_dll(&self.cfg.vs.dll_path) {
                    Some(d) => {
                        ui.label(RichText::new(format!("ライブラリ: {}", w::middle_ellipsis(&d.display().to_string(), 40))).font(regular(size::CAPTION)).color(p.label2));
                    }
                    None => {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("vslib_x64.dll が見つかりません").font(regular(size::CAPTION)).color(p.danger_text));
                            if w::button_plain(ui, p, "場所を指定する").clicked() {
                                self.show_settings = true;
                            }
                        });
                    }
                }
            }
        });

        // 出力
        w::section(ui, p, "出力", |ui| {
            ui.label(RichText::new("出力フォルダ").font(regular(size::CAPTION)).color(p.label2));
            ui.horizontal(|ui| {
                let mut s = self.cfg.output_dir.to_string_lossy().to_string();
                if ui
                    .add(egui::TextEdit::singleline(&mut s).hint_text("空欄なら歌唱ファイルの隣に作ります").desired_width(ui.available_width() - 64.0).margin(Margin::symmetric(8, 5)))
                    .changed()
                {
                    self.cfg.output_dir = PathBuf::from(s);
                }
                if w::button_gray(ui, p, "選択…", true).clicked() {
                    if let Some(d) = rfd::FileDialog::new().pick_folder() {
                        self.cfg.output_dir = d;
                    }
                }
            });
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("作業ファイル: {}", w::middle_ellipsis(&self.cfg.work_root().join("Temp_…").display().to_string(), 36)))
                        .font(regular(size::CAPTION))
                        .color(p.label2),
                );
                if w::button_plain(ui, p, "変更").clicked() {
                    self.show_settings = true;
                }
            });
        });
        w::footnote(ui, p, "実行中はユーザー辞書とエディタ設定を一時的に書き換え、終わったら元に戻します。");
        ui.add_space(8.0);

        if reconvert && self.cfg.sequence_path.exists() {
            self.convert();
        }
    }

    // ───────────────────────── メイン ─────────────────────────
    fn central(&mut self, ctx: &egui::Context, p: &Palette, files_hovered: bool) {
        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.bg).inner_margin(Margin { left: 20, right: 20, top: 6, bottom: 14 }))
            .show(ctx, |ui| {
                self.banners(ui, p, ctx);
                if self.phrases.is_empty() {
                    self.empty_state(ui, p, files_hovered);
                } else {
                    self.phrase_view(ui, p);
                }
            });
    }

    fn banners(&mut self, ui: &mut egui::Ui, p: &Palette, ctx: &egui::Context) {
        if let Some(e) = self.run_error.clone().or_else(|| self.convert_err.clone()) {
            let mut close = false;
            Frame::new().fill(p.danger_soft).corner_radius(CornerRadius::same(14)).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new("⚠").font(bold(18.0)).color(p.danger_text));
                    ui.vertical(|ui| {
                        ui.label(RichText::new("うまくいきませんでした").font(bold(size::HEADLINE)).color(p.label));
                        ui.label(RichText::new(&e).color(p.label));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        if self.run_error.is_some() && w::button_plain(ui, p, "閉じる").clicked() {
                            close = true;
                        }
                    });
                });
            });
            if close {
                self.run_error = None;
            }
            ui.add_space(10.0);
        }
        if let Some(r) = self.result.clone() {
            w::card_frame(p).inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
                    ui.painter().circle_filled(rect.center(), 17.0, p.success);
                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "✓", bold(18.0), egui::Color32::WHITE);
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("できあがり！").font(bold(16.0)).color(p.label));
                            w::chip(ui, p, if r.mixed { "伴奏入り・1 本" } else { "歌声のみ" });
                        });
                        ui.label(RichText::new(w::middle_ellipsis(&r.wav.display().to_string(), 80)).font(regular(size::CAPTION)).color(p.label2));
                    });
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if w::button_tinted(ui, p, "▶ 再生", true).clicked() {
                        open_with_default(&r.wav);
                    }
                    if w::button_gray(ui, p, "フォルダを開く", true).clicked() {
                        if let Some(d) = r.wav.parent() {
                            open_with_default(d);
                        }
                    }
                    if w::button_gray(ui, p, "エディタで開く", !self.busy()).on_hover_text("調声済みのプロジェクトを A.I.VOICE2 Editor で開きます").clicked() {
                        let _ = std::process::Command::new(&self.cfg.editor_exe).arg(&r.project).spawn();
                    }
                    if let Some(v) = &r.vshp {
                        if w::button_gray(ui, p, "VocalShifter で開く", true).on_hover_text(v.display().to_string()).clicked() {
                            open_with_default(v);
                        }
                    }
                    if self.cfg.mix.enabled() {
                        let label = if self.mixing.is_some() {
                            "ミックス中…"
                        } else if r.mixed {
                            "ミックスだけやり直す"
                        } else {
                            "伴奏とミックスする"
                        };
                        if w::button_gray(ui, p, label, self.mixing.is_none() && !self.busy())
                            .on_hover_text("エディタは使わず、書き出し済みの歌声と伴奏を今の音量・ずれで重ね直します")
                            .clicked()
                        {
                            self.remix(ctx);
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if w::button_plain(ui, p, "閉じる").clicked() {
                            self.result = None;
                            self.progress = (0.0, String::new());
                        }
                    });
                });
                if let Some(n) = &self.notice {
                    ui.add_space(4.0);
                    ui.label(RichText::new(n).font(regular(size::CAPTION)).color(p.label2));
                }
            });
            ui.add_space(12.0);
        }
    }

    fn empty_state(&mut self, ui: &mut egui::Ui, p: &Palette, files_hovered: bool) {
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.18).max(20.0));
            w::app_mark(ui, p, self.icon.as_ref(), 72.0);
            ui.add_space(14.0);
            ui.label(RichText::new("キャラクターに歌ってもらおう").font(bold(theme::size::LARGE_TITLE)).color(p.label));
            ui.add_space(4.0);
            ui.label(RichText::new("歌唱ファイルを読み込むと、A.I.VOICE2 Editor を自動で操作して").color(p.label2));
            ui.label(RichText::new("ノートの音程とタイミングに合わせた歌声を作ります。").color(p.label2));
            ui.add_space(20.0);
            ui.allocate_ui(vec2(440.0, 100.0), |ui| {
                if w::drop_zone(ui, p, "♪", "ここに歌唱ファイルをドロップ", "またはクリックして選ぶ（.ust .vsqx .musicxml .svp）", files_hovered, 92.0).clicked() {
                    self.pick_sequence();
                }
            });
            ui.add_space(10.0);
            ui.label(RichText::new("伴奏音源（wav / mp3 など）もドロップすると、最後に 1 本の WAV にまとめます").font(regular(size::CAPTION)).color(p.label2));
        });
    }

    fn phrase_view(&mut self, ui: &mut egui::Ui, p: &Palette) {
        // 見出し
        ui.horizontal(|ui| {
            let title = self.cfg.sequence_path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            ui.label(RichText::new(w::middle_ellipsis(&title, 40)).font(bold(theme::size::TITLE)).color(p.label));
            if let Some(s) = self.summary.clone() {
                ui.add_space(8.0);
                w::chip(ui, p, &format!("{} フレーズ", s.phrases));
                w::chip(ui, p, &format!("{} ノート", s.notes));
                w::chip(ui, p, &format!("{} モーラ", s.moras));
                w::chip(ui, p, &format!("{}:{:04.1}", (s.duration / 60.0) as u32, s.duration % 60.0));
            }
        });
        ui.add_space(8.0);
        let log_h = if self.show_log { 170.0 } else { 34.0 };
        let table_h = (ui.available_height() - log_h).max(120.0);
        let reports = self.result.as_ref().map(|r| r.phrases.clone()).unwrap_or_default();
        w::card_frame(p).inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(table_h - 16.0);
            let mut toggle: Option<usize> = None;
            TableBuilder::new(ui)
                .striped(true)
                .resizable(false)
                .cell_layout(Layout::left_to_right(Align::Center))
                .auto_shrink([false, false])
                .max_scroll_height(table_h - 50.0)
                .column(Column::exact(62.0))
                .column(Column::exact(72.0))
                .column(Column::exact(60.0))
                .column(Column::exact(230.0))
                .column(Column::remainder().clip(true))
                .header(26.0, |mut h| {
                    for t in ["#", "開始", "モーラ", "結果", "歌詞"] {
                        h.col(|ui| {
                            ui.label(RichText::new(t).font(bold(size::CAPTION)).color(p.label2));
                        });
                    }
                })
                .body(|mut body| {
                    for ph in &self.phrases {
                        let open = self.expanded.contains(&ph.index);
                        body.row(30.0, |mut row| {
                            row.col(|ui| {
                                let tri = if open { "▼" } else { "▶" };
                                let r = ui.add(egui::Label::new(RichText::new(format!("{tri}  {}", ph.index + 1)).color(p.label)).sense(Sense::click()));
                                if r.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                if r.clicked() {
                                    toggle = Some(ph.index);
                                }
                            });
                            row.col(|ui| {
                                let s = ph.start_s();
                                ui.label(RichText::new(format!("{}:{:05.2}", (s / 60.0) as u32, s % 60.0)).color(p.label2));
                            });
                            row.col(|ui| {
                                ui.label(RichText::new(ph.moras.len().to_string()).color(p.label2));
                            });
                            row.col(|ui| match reports.iter().find(|r| r.index == ph.index) {
                                Some(r) => {
                                    let good = r.pitch_err_cents_median < 30.0 && !r.mismatch;
                                    let (mark, col) = if r.mismatch { ("⚠ 読み違い", p.warning) } else if good { ("✓", p.success) } else { ("△", p.warning) };
                                    ui.label(RichText::new(mark).font(bold(size::CALLOUT)).color(col));
                                    let mut t = format!("音程 {:.0}c", r.pitch_err_cents_median);
                                    if r.out_of_pitch + r.out_of_speed > 0 {
                                        t.push_str(&format!(" · 範囲外 {}", r.out_of_pitch + r.out_of_speed));
                                    }
                                    ui.label(RichText::new(t).font(regular(size::CAPTION)).color(p.label2))
                                        .on_hover_text(format!("解析結果: {}\n書き出し時点のタイミング誤差: 最大 {:.0} ms（最後のタイムストレッチで補正）", r.editor_moras, r.timing_err_ms_max));
                                }
                                None => {
                                    ui.label(RichText::new("—").color(p.label3));
                                }
                            });
                            row.col(|ui| {
                                ui.label(RichText::new(&ph.text).color(p.label)).on_hover_text(&ph.text);
                            });
                        });
                        if open {
                            for n in &ph.notes {
                                body.row(24.0, |mut row| {
                                    row.col(|_| {});
                                    row.col(|ui| {
                                        ui.label(RichText::new(format!("{:.2}s", n.start_s)).font(regular(size::CAPTION)).color(p.label2));
                                    });
                                    row.col(|ui| {
                                        ui.label(RichText::new(phrase::note_name(n.pitch)).font(regular(size::CAPTION)).color(p.label2));
                                    });
                                    row.col(|ui| {
                                        ui.label(RichText::new(format!("{:.3} 秒 · 長音 {}", n.end_s - n.start_s, n.n_long)).font(regular(size::CAPTION)).color(p.label2));
                                    });
                                    row.col(|ui| {
                                        ui.label(
                                            RichText::new(format!("{}{}{}", n.lyric, "ー".repeat(n.n_long), if n.sokuon_after { "っ" } else { "" }))
                                                .font(regular(size::CALLOUT))
                                                .color(p.accent_text),
                                        );
                                    });
                                });
                            }
                        }
                    }
                });
            if let Some(i) = toggle {
                if !self.expanded.remove(&i) {
                    self.expanded.insert(i);
                }
            }
        });
        // ログ
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("ログ").font(bold(size::CAPTION)).color(p.label2));
            let t = if self.show_log { "隠す" } else { "表示" };
            if w::button_plain(ui, p, t).clicked() {
                self.show_log = !self.show_log;
            }
            if let Some(last) = self.logs.last() {
                if !self.show_log {
                    ui.label(RichText::new(w::middle_ellipsis(last, 90)).font(regular(size::CAPTION)).color(p.label2));
                }
            }
        });
        if self.show_log {
            w::card_frame(p).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical().stick_to_bottom(true).max_height(120.0).auto_shrink([false, false]).show(ui, |ui| {
                    for l in &self.logs {
                        ui.label(RichText::new(l).font(egui::FontId::monospace(11.5)).color(p.label2));
                    }
                });
            });
        }
    }

    fn about(&mut self, ctx: &egui::Context, p: &Palette) {
        let mut open = self.show_about;
        egui::Window::new("A2Sync について")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width(380.0);
                ui.vertical_centered(|ui| {
                    w::app_mark(ui, p, self.icon.as_ref(), 64.0);
                    ui.add_space(6.0);
                    ui.label(RichText::new("A2Sync").font(bold(22.0)).color(p.label));
                    ui.label(RichText::new(format!("Rust 版 {}", env!("CARGO_PKG_VERSION"))).color(p.label2));
                });
                ui.add_space(10.0);
                ui.label("A.I.VOICE2 Editor で話すキャラクターに歌ってもらうための補助ツールです。");
                ui.add_space(4.0);
                ui.label(RichText::new("オリジナルの A2Sync（制作：アウクシ）の動作を参考に Rust で作り直しました。対応エディタ：A.I.VOICE2 Editor 2.15 系").color(p.label2));
                ui.add_space(4.0);
                ui.label(RichText::new("A.I.VOICE2 と各キャラクターの利用規約を守ってご利用ください。").color(p.label2));
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(4.0);
                ui.label(RichText::new("作者").font(bold(size::CAPTION)).color(p.label2));
                ui.horizontal(|ui| {
                    if w::button_tinted(ui, p, "GitHub  @7ewd", true).on_hover_text(GITHUB_URL).clicked() {
                        open_url(GITHUB_URL);
                    }
                    if w::button_tinted(ui, p, "X  @_7ewd_", true).on_hover_text(X_URL).clicked() {
                        open_url(X_URL);
                    }
                });
            });
        self.show_about = open;
    }

    // ───────────────────────── 環境設定 ─────────────────────────
    fn settings_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let mut open = self.show_settings;
        let busy = self.busy();
        egui::Window::new("環境設定")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width(560.0);
                let h = (ctx.screen_rect().height() - 170.0).max(240.0);
                egui::ScrollArea::vertical().max_height(h).min_scrolled_height(h.min(640.0)).show(ui, |ui| {
                    // 作業フォルダ
                    w::section(ui, p, "作業フォルダ", |ui| {
                        ui.label(RichText::new("途中のプロジェクトや書き出した音声（Temp_<名前>）を置く場所です。").font(regular(size::CAPTION)).color(p.label2));
                        ui.add_space(2.0);
                        let mut s = self.cfg.work_root().to_string_lossy().to_string();
                        if ui.add(egui::TextEdit::singleline(&mut s).desired_width(ui.available_width()).margin(Margin::symmetric(8, 5))).changed() {
                            self.cfg.work_root = PathBuf::from(s);
                            self.usage = None;
                        }
                        ui.horizontal(|ui| {
                            if w::button_gray(ui, p, "選択…", !busy).clicked() {
                                if let Some(d) = rfd::FileDialog::new().pick_folder() {
                                    self.cfg.work_root = d;
                                    self.usage = None;
                                    self.save_settings();
                                }
                            }
                            if w::button_gray(ui, p, "フォルダを開く", true).clicked() {
                                let root = self.cfg.work_root();
                                let _ = std::fs::create_dir_all(&root);
                                open_with_default(&root);
                            }
                            if w::button_gray(ui, p, "既定に戻す", !busy).on_hover_text(tune::default_work_root().display().to_string()).clicked() {
                                self.cfg.work_root = tune::default_work_root();
                                self.usage = None;
                                self.save_settings();
                            }
                        });
                        ui.add_space(6.0);
                        if self.usage.is_none() {
                            self.usage = Some(scan_work(&self.cfg.work_root()));
                        }
                        let usage = self.usage.clone().unwrap_or_default();
                        let total: u64 = usage.iter().map(|u| u.1).sum();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("使用量 {}", fmt_bytes(total))).font(bold(size::HEADLINE)).color(p.label));
                            ui.label(RichText::new(format!("（{} 件）", usage.len())).color(p.label2));
                            if w::button_plain(ui, p, "更新").clicked() {
                                self.usage = None;
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if !usage.is_empty() && !busy && w::button_destructive(ui, p, "すべて削除").clicked() {
                                    self.confirm_delete = Some(None);
                                }
                            });
                        });
                        if !usage.is_empty() {
                            ui.add_space(4.0);
                            for (i, (path, size)) in usage.iter().enumerate() {
                                if i > 0 {
                                    w::divider(ui, p);
                                }
                                w::row(ui, p, &w::middle_ellipsis(&file_name(path), 34), &path.display().to_string(), |ui| {
                                    if !busy && w::button_plain(ui, p, "削除").clicked() {
                                        self.confirm_delete = Some(Some(path.clone()));
                                    }
                                    ui.label(RichText::new(fmt_bytes(*size)).color(p.label2));
                                });
                            }
                        }
                    });
                    // A.I.VOICE2 Editor
                    w::section(ui, p, "A.I.VOICE2 Editor", |ui| {
                        ui.add(egui::Label::new(RichText::new(self.cfg.editor_exe.display().to_string()).color(p.label)).wrap());
                        ui.label(
                            RichText::new(match &self.editor_version {
                                Some(v) => format!("バージョン {v}"),
                                None => "バージョンを確認できません".into(),
                            })
                            .font(regular(size::CAPTION))
                            .color(p.label2),
                        );
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            if w::button_gray(ui, p, "選択…", !busy).clicked() {
                                if let Some(f) = rfd::FileDialog::new().add_filter("aivoice.exe", &["exe"]).pick_file() {
                                    self.cfg.editor_exe = f;
                                    self.save_settings();
                                }
                            }
                            if w::button_gray(ui, p, "自動で探す", !busy).clicked() {
                                self.cfg.editor_exe = aiv2::detect_editor_exe();
                                self.save_settings();
                            }
                        });
                    });
                    // VocalShifter
                    w::section(ui, p, "VocalShifter ライブラリ", |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new("VocalShifter 連携には vslib_x64.dll（VocalShifter ライブラリ）が必要です。元の A2Sync の lib フォルダなどにあれば自動で見つけます。")
                                    .font(regular(size::CAPTION))
                                    .color(p.label2),
                            )
                            .wrap(),
                        );
                        ui.add_space(4.0);
                        let found = crate::vslib::find_dll(&self.cfg.vs.dll_path);
                        let shown = found.clone().unwrap_or_else(|| self.cfg.vs.dll_path.clone());
                        ui.add(egui::Label::new(RichText::new(if shown.as_os_str().is_empty() { "（見つかりません）".to_string() } else { shown.display().to_string() }).color(p.label)).wrap());
                        // 読み込めるか確認（パスが変わったときだけ）
                        if let Some(d) = &found {
                            if self.vs_status.as_ref().map(|s| &s.0 != d).unwrap_or(true) {
                                let r = crate::vslib::VsLib::load(d).map(|l| l.version()).map_err(|e| format!("{e:#}"));
                                self.vs_status = Some((d.clone(), r));
                            }
                            if let Some((_, r)) = &self.vs_status {
                                let (t, c) = match r {
                                    Ok(v) => (format!("✓ 読み込めました（バージョン {}.{:02}）", v / 100, v % 100), p.success),
                                    Err(e) => (format!("読み込めません: {e}"), p.danger_text),
                                };
                                ui.label(RichText::new(t).font(regular(size::CAPTION)).color(c));
                            }
                        } else {
                            ui.label(RichText::new("vslib_x64.dll が見つかりません").font(regular(size::CAPTION)).color(p.danger_text));
                        }
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            if w::button_gray(ui, p, "選択…", !busy).clicked() {
                                if let Some(f) = rfd::FileDialog::new().add_filter("vslib_x64.dll", &["dll"]).pick_file() {
                                    self.cfg.vs.dll_path = f;
                                    self.save_settings();
                                }
                            }
                            if w::button_gray(ui, p, "自動で探す", !busy).clicked() {
                                self.cfg.vs.dll_path = PathBuf::new();
                                self.save_settings();
                            }
                        });
                    });
                });
            });
        if self.show_settings && !open {
            self.save_settings();
        }
        self.show_settings = open;

        // 削除の確認
        if let Some(target) = self.confirm_delete.clone() {
            let mut close = false;
            egui::Window::new("作業ファイルの削除")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    ui.set_width(380.0);
                    let what = match &target {
                        Some(pth) => format!("「{}」", file_name(pth)),
                        None => "作業フォルダ内の Temp_ フォルダすべて".to_string(),
                    };
                    ui.label(RichText::new("作業ファイルを削除しますか？").font(bold(size::HEADLINE)).color(p.label));
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(RichText::new(format!("{what}を削除します。完成した WAV やプロジェクト（出力フォルダ）は消えません。この操作は元に戻せません。")).color(p.label2)).wrap());
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if w::button_destructive(ui, p, "削除").clicked() {
                                let root = self.cfg.work_root();
                                let targets: Vec<PathBuf> = match &target {
                                    Some(pth) => vec![pth.clone()],
                                    None => self.usage.clone().unwrap_or_default().into_iter().map(|u| u.0).collect(),
                                };
                                let mut failed = Vec::new();
                                for t in targets {
                                    // 作業フォルダ直下の Temp_* だけを消す
                                    let ok = t.parent() == Some(root.as_path()) && file_name(&t).starts_with("Temp_");
                                    if !ok || std::fs::remove_dir_all(&t).is_err() {
                                        failed.push(file_name(&t));
                                    }
                                }
                                self.notice = if failed.is_empty() { Some("作業ファイルを削除しました".into()) } else { Some(format!("削除できなかったもの: {}", failed.join(", "))) };
                                self.usage = None;
                                close = true;
                            }
                            if w::button_gray(ui, p, "キャンセル", true).clicked() {
                                close = true;
                            }
                        });
                    });
                });
            if close {
                self.confirm_delete = None;
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let dark = match self.theme {
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
            ThemeMode::System => ctx.system_theme().map(|t| t == egui::Theme::Dark).unwrap_or(false),
        };
        let p = theme::palette(dark, self.accent);
        if self.applied != Some(p) {
            theme::apply(ctx, &p);
            self.applied = Some(p);
        }
        self.poll();

        // ドラッグ＆ドロップ（歌唱ファイル / 伴奏音源を拡張子で振り分け）
        let files_hovered = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !self.busy() {
            for f in dropped {
                let e = ext_of(&f);
                if SEQ_EXTENSIONS.contains(&e.as_str()) {
                    self.set_sequence(f);
                } else if INST_EXTENSIONS.contains(&e.as_str()) {
                    self.cfg.mix.inst_path = f;
                    self.save_settings();
                }
            }
        }

        self.menu_bar(ctx, &p);
        self.toolbar(ctx, &p);
        self.sidebar(ctx, &p, files_hovered);
        self.central(ctx, &p, files_hovered);
        if self.show_about {
            self.about(ctx, &p);
        }
        if self.show_settings || self.confirm_delete.is_some() {
            self.settings_window(ctx, &p);
        }
        if self.busy() || self.mixing.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_settings();
        if let Some(r) = &self.running {
            r.cancel.store(true, Ordering::Relaxed);
        }
    }
}

pub fn run() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1240.0, 820.0])
            .with_min_inner_size([980.0, 620.0])
            .with_title("A2Sync")
            .with_icon(Arc::new(app_icon()))
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native("A2Sync", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
