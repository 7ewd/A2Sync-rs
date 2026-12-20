//! 調声パイプライン
//!
//! 1. シーケンス → フレーズ（テキストブロック）
//! 2. ユーザー辞書に歌詞の読みを登録し、エディタを起動してテキストを解析させる
//! 3. モーラごとの話速・高さを書き込んで書き出し → .lab と F0 を測定 → 補正、を繰り返す
//! 4. 最終書き出しの各フレーズを WSOLA でノート位置に合わせて 1 本の wav にする
//! 5. （任意）VocalShifter プロジェクトを作り、タイミングとピッチを補正する

use crate::aiv2::{self, project, userdic, CharacterPreset};
use crate::audio::{self, Audio, PitchAnalyzer, TimeMap};
use crate::backup;
use crate::ctx::Ctx;
use crate::kana;
use crate::lab::{self, LabMora, Phoneme};
use crate::mix::{self, MixSettings};
use crate::phrase::{self, MoraRole, Phrase, ProjectSettings, PITCH_MAX, PITCH_MIN, SPEED_MAX, SPEED_MIN};
use crate::sequence;
use crate::vslib::{self, VsLib, VsSettings};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RunConfig {
    pub sequence_path: PathBuf,
    pub track: usize,
    pub character: String,
    pub output_dir: PathBuf,
    pub editor_exe: PathBuf,
    pub project: ProjectSettings,
    /// 補正の回数（書き出し回数はこれ + 1）
    pub iterations: u32,
    /// ユーザー辞書で読みを固定する
    pub use_user_dict: bool,
    /// 最後にタイムストレッチでノート位置へ合わせる
    pub time_stretch: bool,
    /// 完了後にエディタで最終プロジェクトを開く
    pub reopen_editor: bool,
    /// 作業ファイルを残す
    pub keep_work_files: bool,
    /// 伴奏音源とのミックス
    pub mix: MixSettings,
    /// 作業ファイルの置き場所（この中に Temp_<名前> を作る）
    pub work_root: PathBuf,
    /// VocalShifter 連携
    pub vs: VsSettings,
}

/// 既定の作業フォルダ（ドキュメント\A2Sync）
pub fn default_work_root() -> PathBuf {
    aiv2::documents_dir().join("A2Sync")
}

impl RunConfig {
    pub fn work_root(&self) -> PathBuf {
        if self.work_root.as_os_str().is_empty() {
            default_work_root()
        } else {
            self.work_root.clone()
        }
    }
}

impl Default for RunConfig {
    fn default() -> Self {
        Self {
            sequence_path: PathBuf::new(),
            track: 1,
            character: String::new(),
            output_dir: PathBuf::new(),
            editor_exe: aiv2::detect_editor_exe(),
            project: ProjectSettings::default(),
            iterations: 2,
            use_user_dict: true,
            time_stretch: true,
            reopen_editor: false,
            keep_work_files: true,
            mix: MixSettings::default(),
            work_root: default_work_root(),
            vs: VsSettings::default(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct PhraseReport {
    pub index: usize,
    pub text: String,
    pub editor_moras: String,
    pub mismatch: bool,
    pub timing_err_ms_max: f64,
    pub pitch_err_cents_median: f64,
    pub out_of_speed: usize,
    pub out_of_pitch: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct RunResult {
    /// 最終的な 1 本の WAV（伴奏ありならミックス、なしなら歌声）
    pub wav: PathBuf,
    /// 歌声のみの WAV
    pub vocal_wav: PathBuf,
    /// 伴奏とミックスしたか
    pub mixed: bool,
    /// VocalShifter プロジェクト
    pub vshp: Option<PathBuf>,
    pub project: PathBuf,
    pub phrases: Vec<PhraseReport>,
}

/// シーケンスを読み込んでフレーズを作る（「変換」ボタン）
pub fn convert(path: &Path, track: usize, ps: &ProjectSettings) -> Result<(sequence::Sequence, Vec<Phrase>)> {
    let seq = sequence::load(path, track)?;
    let phrases = phrase::build_phrases(&seq.notes, ps);
    if phrases.is_empty() {
        bail!("歌詞付きのノートがありません（トラック番号・歌詞を確認してください）");
    }
    Ok((seq, phrases))
}

/// a の各要素に対応する b の添字（編集距離による対応付け）
pub fn align<T: PartialEq>(a: &[T], b: &[T]) -> Vec<Option<usize>> {
    let (n, m) = (a.len(), b.len());
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in 0..=n {
        dp[i][0] = i as u32;
    }
    for j in 0..=m {
        dp[0][j] = j as u32;
    }
    for i in 1..=n {
        for j in 1..=m {
            let sub = dp[i - 1][j - 1] + if a[i - 1] == b[j - 1] { 0 } else { 1 };
            dp[i][j] = sub.min(dp[i - 1][j] + 1).min(dp[i][j - 1] + 1);
        }
    }
    let mut out = vec![None; n];
    let (mut i, mut j) = (n, m);
    while i > 0 && j > 0 {
        let sub = dp[i - 1][j - 1] + if a[i - 1] == b[j - 1] { 0 } else { 1 };
        if dp[i][j] == sub {
            out[i - 1] = Some(j - 1);
            i -= 1;
            j -= 1;
        } else if dp[i][j] == dp[i - 1][j] + 1 {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    // 対応の無いものは近傍で埋める
    let mut last: Option<usize> = None;
    for v in out.iter_mut() {
        if v.is_none() {
            *v = last;
        } else {
            last = *v;
        }
    }
    let mut next: Option<usize> = None;
    for v in out.iter_mut().rev() {
        if v.is_none() {
            *v = next;
        } else {
            next = *v;
        }
    }
    out
}

fn kata_vowel_keys(moras: &[String]) -> Vec<char> {
    let mut prev = 'a';
    moras
        .iter()
        .map(|m| {
            let h = kana::kata_to_hira(m);
            let v = if h == "ー" { prev } else { kana::mora_vowel(&h).unwrap_or(prev) };
            if v != 'Q' && v != 'N' {
                prev = v;
            }
            v
        })
        .collect()
}

fn lab_vowel_keys(lm: &[LabMora]) -> Vec<char> {
    lm.iter()
        .map(|m| {
            let p = m.phonemes.last().map(|s| s.as_str()).unwrap_or("");
            match p {
                "N" => 'N',
                "Q" | "cl" | "q" => 'Q',
                _ => p.chars().next().map(|c| c.to_ascii_lowercase()).unwrap_or('a'),
            }
        })
        .collect()
}

/// 1 フレーズ分の調声状態
struct PhraseState {
    /// エディタ側モーラ（カタカナ）
    ed_moras: Vec<String>,
    /// 自分のモーラ i → エディタ側モーラ
    ours_to_ed: Vec<Option<usize>>,
    /// エディタ側モーラ j → 自分のモーラ
    ed_to_ours: Vec<usize>,
    speeds: Vec<f64>,
    pitches: Vec<f64>,
    report: PhraseReport,
}

/// 書き出し結果の 1 フレーズ
struct Exported {
    wav_path: PathBuf,
    audio: Audio,
    phonemes: Vec<Phoneme>,
    lab_moras: Vec<LabMora>,
    /// エディタ側モーラ j → lab モーラ
    ed_to_lab: Vec<Option<usize>>,
}

fn load_export(wav: &Path, labp: &Path, st: &PhraseState) -> Result<Exported> {
    let audio = audio::read_wav(wav).with_context(|| format!("{} を読めません", wav.display()))?;
    let phonemes = lab::read_lab(labp)?;
    let lab_moras = lab::group_moras(&phonemes);
    let ed_to_lab = if lab_moras.len() == st.ed_moras.len() {
        (0..lab_moras.len()).map(Some).collect()
    } else {
        align(&kata_vowel_keys(&st.ed_moras), &lab_vowel_keys(&lab_moras))
    };
    Ok(Exported { wav_path: wav.to_path_buf(), audio, phonemes, lab_moras, ed_to_lab })
}

/// 測定して話速・高さを補正する。戻り値は (最大タイミング誤差 ms, 音高誤差中央値 cents)
fn measure_and_update(phr: &Phrase, st: &mut PhraseState, ex: &Exported, ps: &ProjectSettings, update: bool) -> (f64, f64) {
    let pa = PitchAnalyzer::new(&ex.audio);
    let n = st.ed_moras.len();
    let mut max_err: f64 = 0.0;
    let mut cents: Vec<f64> = Vec::new();
    let mut out_speed = 0;
    let mut out_pitch = 0;
    for j in 0..n {
        let Some(li) = ex.ed_to_lab[j] else { continue };
        let lm = &ex.lab_moras[li];
        let next_v = if j + 1 < n {
            ex.ed_to_lab[j + 1].map(|k| ex.lab_moras[k].vowel_start).filter(|v| *v > lm.vowel_start)
        } else {
            None
        };
        let measured = match next_v {
            Some(v) => v - lm.vowel_start,
            None => lm.end - lm.vowel_start,
        }
        .max(0.005);
        let oi = st.ed_to_ours[j];
        let om = &phr.moras[oi];
        // 1 つの自分のモーラに複数のエディタ側モーラが対応する場合は等分
        let share = st.ed_to_ours.iter().filter(|&&x| x == oi).count().max(1) as f64;
        let target = om.target_len() / share;
        max_err = max_err.max((measured - target).abs() * 1000.0);
        if update {
            let fixed_head = om.role == MoraRole::Head && ps.force_target_head;
            if !fixed_head {
                let ratio = (measured / target).clamp(0.4, 2.5);
                let ns = st.speeds[j] * ratio;
                if ns < SPEED_MIN - 1e-9 || ns > SPEED_MAX + 1e-9 {
                    out_speed += 1;
                }
                st.speeds[j] = ns.clamp(SPEED_MIN, SPEED_MAX);
            }
        }
        // ピッチ（母音部分の中央）
        let vowel_ph = lm.phonemes.last().map(|s| s.as_str()).unwrap_or("");
        if matches!(vowel_ph, "Q" | "cl" | "q") {
            continue;
        }
        let d = lm.end - lm.vowel_start;
        let target_hz = phrase::midi_to_hz(om.pitch);
        let f = pa.median_f0(lm.vowel_start + d * 0.2, lm.end - d * 0.2, 60.0, 1100.0);
        if let Some(f) = f {
            cents.push((1200.0 * (f / target_hz).log2()).abs());
            if update {
                let ratio = (target_hz / f).clamp(0.6, 1.7);
                let np = st.pitches[j] * ratio;
                if np < PITCH_MIN - 1e-9 || np > PITCH_MAX + 1e-9 {
                    out_pitch += 1;
                }
                st.pitches[j] = np.clamp(PITCH_MIN, PITCH_MAX);
            }
        }
    }
    // 促音など測れなかったモーラは前のモーラの高さを引き継ぐ
    if update {
        for j in 1..n {
            let vowel_ph = ex.ed_to_lab[j].and_then(|k| ex.lab_moras[k].phonemes.last().cloned()).unwrap_or_default();
            if matches!(vowel_ph.as_str(), "Q" | "cl" | "q") {
                st.pitches[j] = st.pitches[j - 1];
            }
        }
        st.report.out_of_speed = out_speed;
        st.report.out_of_pitch = out_pitch;
    }
    cents.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let med = cents.get(cents.len() / 2).copied().unwrap_or(0.0);
    (max_err, med)
}

fn write_project(base: &Value, states: &[PhraseState], preset: &CharacterPreset, ps: &ProjectSettings, path: &Path) -> Result<()> {
    let mut v = base.clone();
    if let Some(tbs) = v.get_mut("textblocks").and_then(|t| t.as_array_mut()) {
        for (tb, st) in tbs.iter_mut().zip(states) {
            project::apply_tuning(tb, &st.speeds, &st.pitches, preset, ps);
        }
    }
    aiv2::write_json_compact(path, &v)
}

fn sanitize_name(s: &str) -> String {
    s.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect()
}

/// パイプライン全体
pub fn run(cfg: &RunConfig, ctx: &Ctx) -> Result<RunResult> {
    let mut ps = cfg.project.clone();
    ps.clamp();
    ctx.stage(0.0, 0.03, "シーケンスファイルの読み込み");
    let (_seq, phrases) = convert(&cfg.sequence_path, cfg.track, &ps)?;
    let n_moras: usize = phrases.iter().map(|p| p.moras.len()).sum();
    ctx.log(&format!("フレーズ数 {} / モーラ数 {}", phrases.len(), n_moras));

    let presets = aiv2::load_presets().context("キャラクタープリセット (characters.vpcx) を読めません")?;
    let preset = presets
        .iter()
        .find(|p| p.name == cfg.character)
        .cloned()
        .with_context(|| format!("キャラクター「{}」が見つかりません", cfg.character))?;

    if cfg.mix.enabled() && !cfg.mix.inst_path.exists() {
        bail!("伴奏音源が見つかりません: {}", cfg.mix.inst_path.display());
    }
    let name = sanitize_name(cfg.sequence_path.file_stem().and_then(|s| s.to_str()).unwrap_or("a2sync"));
    let out_dir = if cfg.output_dir.as_os_str().is_empty() {
        cfg.sequence_path.parent().unwrap_or(Path::new(".")).join(format!("{name}_A2Sync"))
    } else {
        cfg.output_dir.clone()
    };
    std::fs::create_dir_all(&out_dir).with_context(|| format!("出力フォルダを作れません: {}", out_dir.display()))?;
    let work = cfg.work_root().join(format!("Temp_{name}"));
    if work.exists() {
        let _ = std::fs::remove_dir_all(&work);
    }
    std::fs::create_dir_all(&work)?;
    ctx.log(&format!("出力先: {}", out_dir.display()));

    // --- エディタ準備 ---
    ctx.stage(0.03, 0.05, "A.I.VOICE2 Editor の準備");
    aiv2::editor::Editor::close_running(ctx)?;
    backup::recover_all(ctx);

    let settings_path = aiv2::app_settings_path();
    let result = (|| -> Result<RunResult> {
        if let Ok(mut s) = aiv2::read_json(&settings_path) {
            let changed = aiv2::patch_app_settings(&mut s);
            if !changed.is_empty() {
                backup::save("app_settings", &settings_path)?;
                std::fs::write(&settings_path, serde_json::to_vec(&s)?)?;
                ctx.log(&format!("エディタの設定を一時的に変更しました: {}", changed.join(", ")));
            }
        } else {
            ctx.log("注意: app_settings.json を読めませんでした（書き出し時に .lab が出力される設定か確認してください）");
        }
        let wdic = aiv2::user_word_dic_path();
        if cfg.use_user_dict {
            backup::save("user_wdic", &wdic)?;
            let original = std::fs::read_to_string(&wdic).ok();
            let mut entries: Vec<userdic::WordEntry> = Vec::new();
            for p in &phrases {
                for chunk in userdic::chunk_text(&p.text, 30) {
                    let e = userdic::WordEntry::for_lyric(&chunk, 0);
                    if !entries.iter().any(|x| x.head == e.head) {
                        entries.push(e);
                    }
                }
            }
            userdic::write_with_entries(&wdic, original.as_deref(), &entries)?;
            ctx.log(&format!("ユーザー辞書に歌詞の読みを {} 件一時登録しました", entries.len()));
        }

        // --- 解析 ---
        let p0 = work.join(format!("{name}_analyze.aieprojx"));
        aiv2::write_json_compact(&p0, &project::build_initial(&phrases, &preset, &ps))?;
        let ed = aiv2::editor::Editor::launch(&cfg.editor_exe, &p0, ctx)?;
        let r = tune_with_editor(cfg, ctx, &ed, &phrases, &preset, &ps, &p0, &work, &out_dir, &name);
        // 後片付け
        ctx.log("エディタを終了します");
        if let Err(e) = ed.close() {
            ctx.log(&format!("注意: {e:#}"));
        }
        r
    })();
    // 書き換えたファイルを戻す
    backup::restore("user_wdic", ctx).ok();
    backup::restore("app_settings", ctx).ok();
    let res = result?;
    if !cfg.keep_work_files {
        let _ = std::fs::remove_dir_all(&work);
    }
    if cfg.reopen_editor {
        ctx.log("最終プロジェクトをエディタで開きます");
        let _ = std::process::Command::new(&cfg.editor_exe).arg(&res.project).spawn();
    }
    ctx.stage(1.0, 0.0, "完了");
    Ok(res)
}

#[allow(clippy::too_many_arguments)]
fn tune_with_editor(
    cfg: &RunConfig,
    ctx: &Ctx,
    ed: &aiv2::editor::Editor,
    phrases: &[Phrase],
    preset: &CharacterPreset,
    ps: &ProjectSettings,
    p0: &Path,
    work: &Path,
    out_dir: &Path,
    name: &str,
) -> Result<RunResult> {
    ctx.stage(0.08, 0.17, "テキスト解析");
    let texts: Vec<String> = phrases.iter().map(|p| p.text.clone()).collect();
    ed.analyze_blocks(&texts)?;
    let mut base: Value = Value::Null;
    for attempt in 0..6 {
        ed.save(p0)?;
        base = aiv2::read_json(p0)?;
        let tbs = project::textblocks(&base);
        let missing: Vec<usize> = tbs.iter().enumerate().filter(|(_, tb)| !project::is_analyzed(tb)).map(|(i, _)| i + 1).collect();
        if tbs.len() != phrases.len() {
            bail!("テキストブロック数が一致しません（{} / {}）", tbs.len(), phrases.len());
        }
        if missing.is_empty() {
            break;
        }
        if attempt == 5 {
            bail!("テキストブロック {:?} が解析されませんでした", missing);
        }
        ctx.log(&format!("解析待ち: {:?}", missing));
        std::thread::sleep(std::time::Duration::from_millis(1500));
    }
    // 読みは imkana に保存されたので辞書はもう不要
    backup::restore("user_wdic", ctx).ok();

    // モーラ対応付け
    let mut states: Vec<PhraseState> = Vec::new();
    for (p, tb) in phrases.iter().zip(project::textblocks(&base)) {
        let ed_moras = project::block_moras(tb);
        let ours: Vec<String> = p.moras.iter().map(|m| kana::mora_key(&m.kana)).collect();
        let ed_keys: Vec<String> = ed_moras.iter().map(|m| kana::mora_key(&kana::kata_to_hira(m))).collect();
        let ours_to_ed = if ours.len() == ed_keys.len() { (0..ours.len()).map(Some).collect() } else { align(&ours, &ed_keys) };
        let ed_to_ours_opt = align(&ed_keys, &ours);
        let ed_to_ours: Vec<usize> = ed_to_ours_opt.iter().map(|o| o.unwrap_or(0)).collect();
        let mismatch = ours != ed_keys;
        if mismatch {
            ctx.log(&format!(
                "注意: フレーズ {} の読みが歌詞と異なります\n  歌詞: {}\n  解析: {}",
                p.index + 1,
                ours.join(""),
                ed_moras.join("")
            ));
        }
        let speeds: Vec<f64> = ed_to_ours.iter().map(|&i| phrase::initial_speed(&p.moras[i], ps)).collect();
        let pitches = vec![1.0; ed_moras.len()];
        states.push(PhraseState {
            report: PhraseReport { index: p.index, text: p.text.clone(), editor_moras: ed_moras.join(""), mismatch, ..Default::default() },
            ed_moras,
            ours_to_ed,
            ed_to_ours,
            speeds,
            pitches,
        });
    }

    // 調声ループ
    let iters = cfg.iterations.min(8);
    let final_project = out_dir.join(format!("{name}.aieprojx"));
    let mut exported: Vec<Exported> = Vec::new();
    for k in 0..=iters {
        let is_final = k == iters;
        let start = 0.25 + 0.6 * (k as f32 / (iters + 1) as f32);
        ctx.stage(start, 0.6 / (iters + 1) as f32, &if is_final { "最終書き出し".to_string() } else { format!("調声 {}/{}", k + 1, iters) });
        let pk = if is_final { final_project.clone() } else { work.join(format!("{name}_tune{}.aieprojx", k + 1)) };
        write_project(&base, &states, preset, ps, &pk)?;
        ctx.progress_sub(0.05, "プロジェクトを開いています");
        ed.open(&pk)?;
        let exp_dir = work.join(if is_final { "export_final".to_string() } else { format!("export_{}", k + 1) });
        ctx.progress_sub(0.15, "書き出し中");
        let files = ed.export_all(&exp_dir, phrases.len())?;
        if files.len() < phrases.len() {
            bail!("書き出されたファイル数が足りません（{} / {}）", files.len(), phrases.len());
        }
        ctx.progress_sub(0.8, "測定中");
        exported.clear();
        let mut worst_ms: f64 = 0.0;
        let mut cents_all: Vec<f64> = Vec::new();
        for (i, (wav, labp)) in files.iter().enumerate().take(phrases.len()) {
            let ex = load_export(wav, labp, &states[i])?;
            let (err_ms, cents) = measure_and_update(&phrases[i], &mut states[i], &ex, ps, !is_final);
            states[i].report.timing_err_ms_max = err_ms;
            states[i].report.pitch_err_cents_median = cents;
            worst_ms = worst_ms.max(err_ms);
            cents_all.push(cents);
            exported.push(ex);
        }
        cents_all.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let out_s: usize = states.iter().map(|s| s.report.out_of_speed).sum();
        let out_p: usize = states.iter().map(|s| s.report.out_of_pitch).sum();
        ctx.log(&format!(
            "  最大タイミング誤差 {:.0} ms / 音高誤差(中央値) {:.0} cents / 話速範囲外 {} / 高さ範囲外 {}",
            worst_ms,
            cents_all.get(cents_all.len() / 2).copied().unwrap_or(0.0),
            out_s,
            out_p
        ));
    }

    // 合成
    ctx.stage(0.86, 0.13, "音声の結合");
    let main_wav = out_dir.join(format!("{name}.wav"));
    let vocal_wav = if cfg.mix.enabled() { out_dir.join(format!("{name}_vocal.wav")) } else { main_wav.clone() };
    let lab_path = out_dir.join(format!("{name}.lab"));
    assemble(phrases, &states, &exported, cfg.time_stretch, &vocal_wav, &lab_path, ctx)?;
    let mut vshp = None;
    if cfg.vs.enabled {
        ctx.progress_sub(0.85, "VocalShifter プロジェクトを作成中");
        match build_vocalshifter(cfg, phrases, &states, &exported, out_dir, work, name, ctx) {
            Ok((v, rendered)) => {
                vshp = Some(v);
                if let Some(r) = rendered {
                    std::fs::copy(&r, &vocal_wav).context("VocalShifter の書き出し結果をコピーできません")?;
                    ctx.log("VocalShifter でタイミングとピッチを補正した歌声を使います");
                }
            }
            Err(e) => ctx.log(&format!("注意: VocalShifter の処理に失敗しました（通常の結果を保存しました）: {e:#}")),
        }
    }
    let mut mixed = false;
    let mut wav_path = vocal_wav.clone();
    if cfg.mix.enabled() {
        ctx.progress_sub(0.95, "伴奏とミックス中");
        match mix::mix_files(&vocal_wav, &cfg.mix, &main_wav) {
            Ok(r) => {
                mixed = true;
                wav_path = main_wav.clone();
                ctx.log(&format!("伴奏とミックスしました（{:.1} 秒 / {} Hz）", r.duration_s, r.sample_rate));
                if r.reduced_db > 0.05 {
                    ctx.log(&format!("音割れを防ぐため全体を {:.1} dB 下げました", r.reduced_db));
                }
            }
            Err(e) => ctx.log(&format!("注意: 伴奏とのミックスに失敗しました（歌声のみ保存しました）: {e:#}")),
        }
    }
    // レポート
    let report: Vec<PhraseReport> = states.iter().map(|s| s.report.clone()).collect();
    std::fs::write(work.join("report.json"), serde_json::to_vec_pretty(&report)?)?;
    ctx.log(&format!("出力: {}", wav_path.display()));
    ctx.log(&format!("プロジェクト: {}", final_project.display()));
    Ok(RunResult { wav: wav_path, vocal_wav, mixed, vshp, project: final_project, phrases: report })
}

/// 制御点 (目標時刻 dst, 書き出し音声内の時刻 src)。各モーラの母音開始をノート位置へ。
fn phrase_points(p: &Phrase, st: &PhraseState, ex: &Exported) -> Vec<(f64, f64)> {
    let mut pts: Vec<(f64, f64)> = Vec::new();
    for (i, m) in p.moras.iter().enumerate() {
        let Some(j) = st.ours_to_ed[i] else { continue };
        // 同じエディタ側モーラに対応する最初の自分のモーラのみ
        if i > 0 && st.ours_to_ed[i - 1] == Some(j) {
            continue;
        }
        let Some(li) = ex.ed_to_lab.get(j).copied().flatten() else { continue };
        pts.push((m.target_start, ex.lab_moras[li].vowel_start));
    }
    if let Some(last) = ex.lab_moras.last() {
        pts.push((p.end_s(), last.end));
    }
    // 単調増加にする
    let mut out: Vec<(f64, f64)> = Vec::new();
    for q in pts {
        if let Some(l) = out.last() {
            if q.0 <= l.0 + 1e-3 || q.1 <= l.1 + 1e-3 {
                continue;
            }
        }
        out.push(q);
    }
    out
}

/// 書き出し音声内の時刻 → 目標音高 (MIDI) の区間（母音開始で切り替え）
fn pitch_segments(p: &Phrase, st: &PhraseState, ex: &Exported) -> Vec<(f64, f64)> {
    let mut segs: Vec<(f64, f64)> = Vec::new();
    for (i, m) in p.moras.iter().enumerate() {
        let Some(j) = st.ours_to_ed[i] else { continue };
        let Some(li) = ex.ed_to_lab.get(j).copied().flatten() else { continue };
        let t = ex.lab_moras[li].vowel_start;
        if segs.last().map(|l| t > l.0).unwrap_or(true) {
            segs.push((t, m.pitch));
        }
    }
    segs
}

fn target_cent(segs: &[(f64, f64)], t: f64) -> Option<f64> {
    if segs.is_empty() {
        return None;
    }
    let k = segs.partition_point(|s| s.0 <= t);
    let cur = if k == 0 { segs[0].1 } else { segs[k - 1].1 };
    let mut c = vslib::midi_to_cent(cur);
    // 切り替わりの前後 30ms はなめらかにつなぐ
    const W: f64 = 0.03;
    if k > 0 && t - segs[k - 1].0 < W && k >= 2 {
        let a = vslib::midi_to_cent(segs[k - 2].1);
        let x = 0.5 + (t - segs[k - 1].0) / (2.0 * W);
        c = a + (c - a) * x;
    } else if k < segs.len() && segs[k].0 - t < W {
        let b = vslib::midi_to_cent(segs[k].1);
        let x = 0.5 - (segs[k].0 - t) / (2.0 * W);
        c = c + (b - c) * x;
    }
    Some(c)
}

/// VocalShifter プロジェクトを作る。戻り値は (.vshp, VocalShifter で書き出した wav)
fn build_vocalshifter(
    cfg: &RunConfig,
    phrases: &[Phrase],
    states: &[PhraseState],
    exported: &[Exported],
    out_dir: &Path,
    work: &Path,
    name: &str,
    ctx: &Ctx,
) -> Result<(PathBuf, Option<PathBuf>)> {
    let dll = vslib::find_dll(&cfg.vs.dll_path).context("vslib_x64.dll が見つかりません（環境設定で VocalShifter ライブラリの場所を指定してください）")?;
    let lib = VsLib::load(&dll)?;
    let v = lib.version();
    ctx.log(&format!("VocalShifter ライブラリ {}.{:02} を使います: {}", v / 100, v % 100, dll.display()));
    let sr = exported.first().map(|e| e.audio.sr).unwrap_or(48000);
    let srf = sr as f64;
    // .vshp から参照される音声は出力フォルダにコピーしておく（作業ファイルを消しても開けるように）
    let audio_dir = out_dir.join(format!("{name}_vocalshifter"));
    if audio_dir.exists() {
        let _ = std::fs::remove_dir_all(&audio_dir);
    }
    std::fs::create_dir_all(&audio_dir)?;
    let prj = lib.new_project(sr as i32)?;
    let strength = cfg.vs.pitch_correction.clamp(0.0, 1.0) as f64;
    for (pi, ((p, st), ex)) in phrases.iter().zip(states).zip(exported).enumerate() {
        ctx.progress_sub(pi as f32 / phrases.len() as f32, &format!("VocalShifter: フレーズ {}/{}", pi + 1, phrases.len()));
        let pts = phrase_points(p, st, ex);
        if pts.is_empty() {
            continue;
        }
        let wav = audio_dir.join(format!("phrase_{:03}.wav", pi + 1));
        std::fs::copy(&ex.wav_path, &wav)?;
        let item = prj.add_item(&wav)?;
        let mut info = prj.item_info(item)?;
        let out_start = pts[0].0 - pts[0].1;
        if out_start < 0.0 {
            ctx.log(&format!("注意: フレーズ {} は曲の先頭より前から始まるため、少し後ろにずれます", pi + 1));
        }
        info.offset = (out_start * srf).round().max(0.0) as i32;
        prj.set_item_info(item, &info)?;
        // タイミング制御点（アイテム内のサンプル位置: 編集前 → 編集後）
        let org = info.sample_org;
        let (mut last_b, mut last_a) = (0i32, 0i32);
        for &(dst, src) in pts.iter() {
            let b = (src * srf).round() as i32;
            let a = ((dst - out_start) * srf).round() as i32;
            if b <= last_b + 8 || a <= last_a + 8 || b >= org - 8 {
                continue;
            }
            prj.add_time_point(item, b, a)?;
            last_b = b;
            last_a = a;
        }
        let tps = prj.time_points(item)?;
        if let Some(n) = tps.len().checked_sub(1) {
            prj.set_time_point(item, n as i32, org, last_a + (org - last_b))?;
        }
        // ピッチ補正（有声の制御点だけ、ノートの音高へ寄せる）
        if strength > 0.0 && info.ctrl_pnt_ps > 0 {
            let segs = pitch_segments(p, st, ex);
            for k in 0..info.ctrl_pnt_num {
                let t = k as f64 / info.ctrl_pnt_ps as f64;
                let mut cp = prj.ctrl_point(item, k)?;
                if cp.pit_flg_org == 0 || cp.pit_org <= 0 {
                    continue;
                }
                let Some(target) = target_cent(&segs, t) else { continue };
                let org_c = cp.pit_org as f64;
                cp.pit_edit = (org_c + strength * (target - org_c)).round() as i32;
                cp.pit_flg_edit = 1;
                prj.set_ctrl_point(item, k, &cp)?;
            }
        }
    }
    let vshp = out_dir.join(format!("{name}.vshp"));
    prj.save(&vshp)?;
    ctx.log(&format!("VocalShifter プロジェクト: {}", vshp.display()));
    let rendered = if cfg.vs.use_render {
        ctx.progress_sub(0.95, "VocalShifter で書き出し中");
        let w = work.join(format!("{name}_vocalshifter.wav"));
        prj.export_wave(&w)?;
        Some(w)
    } else {
        None
    };
    Ok((vshp, rendered))
}

/// 各フレーズの書き出し音声をノート位置に合わせて 1 本にする
fn assemble(
    phrases: &[Phrase],
    states: &[PhraseState],
    exported: &[Exported],
    stretch: bool,
    wav_path: &Path,
    lab_path: &Path,
    ctx: &Ctx,
) -> Result<()> {
    let sr = exported.first().map(|e| e.audio.sr).unwrap_or(48000);
    let mut song: Vec<f32> = Vec::new();
    let mut all_ph: Vec<Phoneme> = Vec::new();
    for (pi, ((p, st), ex)) in phrases.iter().zip(states).zip(exported).enumerate() {
        ctx.progress_sub(pi as f32 / phrases.len() as f32, &format!("フレーズ {}/{}", pi + 1, phrases.len()));
        let mut pts = phrase_points(p, st, ex);
        if pts.is_empty() {
            continue;
        }
        if !stretch {
            let (d, s) = pts[0];
            pts = vec![(d, s)];
        }
        let map = TimeMap::new(pts.clone())?;
        // 出力範囲（音声全体が収まるように）
        let first = map.points[0];
        let lastp = *map.points.last().unwrap();
        let out_start = first.0 - first.1;
        let out_end = lastp.0 + (ex.audio.duration() - lastp.1).max(0.0);
        let seg = audio::wsola(&ex.audio.data, sr, &map, out_start, out_end);
        let start_idx = (out_start * sr as f64).round() as i64;
        let need = (start_idx + seg.len() as i64).max(0) as usize;
        if song.len() < need {
            song.resize(need, 0.0);
        }
        for (k, v) in seg.iter().enumerate() {
            let idx = start_idx + k as i64;
            if idx >= 0 {
                song[idx as usize] += *v;
            }
        }
        // lab も同じ写像で移す（src → dst）
        let fwd = TimeMap::new(map.points.iter().map(|&(d, s)| (s, d)).collect())?;
        for ph in &ex.phonemes {
            if matches!(ph.ph.as_str(), "pau" | "sil") {
                continue;
            }
            all_ph.push(Phoneme { start: fwd.src_at(ph.start).max(0.0), end: fwd.src_at(ph.end).max(0.0), ph: ph.ph.clone() });
        }
    }
    song.extend(std::iter::repeat(0.0).take(sr as usize / 2));
    let peak = song.iter().fold(0f32, |a, &b| a.max(b.abs()));
    if peak > 0.999 {
        let g = 0.98 / peak;
        song.iter_mut().for_each(|v| *v *= g);
    }
    audio::write_wav(wav_path, &Audio { sr, data: song })?;
    // 無音区間を pau で埋めた lab
    all_ph.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap());
    let mut lab_out: Vec<Phoneme> = Vec::new();
    let mut t = 0.0;
    for ph in all_ph {
        if ph.start > t + 1e-4 {
            lab_out.push(Phoneme { start: t, end: ph.start, ph: "pau".into() });
        }
        let s = ph.start.max(t);
        let e = ph.end.max(s);
        lab_out.push(Phoneme { start: s, end: e, ph: ph.ph });
        t = e;
    }
    lab::write_lab(lab_path, &lab_out)?;
    Ok(())
}
