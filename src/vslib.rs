//! VocalShifter ライブラリ (vslib_x64.dll, あっきー氏) の動的読み込み
//!
//! DLL は同梱せず、利用者の PC にあるもの（元の A2Sync の lib フォルダなど）を読み込む。
//! 構造体の並びは実際の DLL の出力値から確認したもの:
//!   VSPRJINFO  = { double masterVolume; int sampFreq; }
//!   VSITEMINFO = { char fileName[256]; int sampFreq, channel, sampleOrg, sampleEdit, ctrlPntPs, ctrlPntNum, synthMode, trackNum, offset; }
//!   VSCPINFOEX = { double dynOrg, dynEdit, volume, pan, spcDyn; int pitAna, pitOrg, pitEdit, formant, pitFlgOrg, pitFlgEdit, breathiness, eq1, eq2; }
//! ピッチは C4 = 6000 とする 1 セント単位。タイミング制御点はサンプル単位。

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct VsSettings {
    /// VocalShifter プロジェクト (.vshp) を出力する
    pub enabled: bool,
    /// vslib_x64.dll の場所（空なら自動で探す）
    pub dll_path: PathBuf,
    /// VocalShifter で書き出した歌声を最終結果に使う
    pub use_render: bool,
    /// ピッチ補正の強さ (0.0〜1.0)
    pub pitch_correction: f32,
}

impl Default for VsSettings {
    fn default() -> Self {
        Self { enabled: false, dll_path: PathBuf::new(), use_render: true, pitch_correction: 0.6 }
    }
}

/// vslib_x64.dll を探す
pub fn find_dll(configured: &Path) -> Option<PathBuf> {
    if !configured.as_os_str().is_empty() {
        return configured.exists().then(|| configured.to_path_buf());
    }
    let exe = crate::ctx::exe_dir();
    let local = crate::aiv2::local_appdata_dir();
    let cands = [
        exe.join("vslib_x64.dll"),
        exe.join("lib").join("vslib_x64.dll"),
        local.join(r"Programs\Auxilyrica\A2Sync\lib\vslib_x64.dll"),
        PathBuf::from(r"C:\Program Files\VocalShifter\vslib_x64.dll"),
    ];
    cands.into_iter().find(|p| p.exists())
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PrjInfo {
    pub master_volume: f64,
    pub samp_freq: i32,
    _pad: [u8; 64],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ItemInfo {
    pub file_name: [u8; 256],
    pub samp_freq: i32,
    pub channel: i32,
    pub sample_org: i32,
    pub sample_edit: i32,
    pub ctrl_pnt_ps: i32,
    pub ctrl_pnt_num: i32,
    pub synth_mode: i32,
    pub track_num: i32,
    pub offset: i32,
    _pad: [u8; 64],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct CpInfo {
    pub dyn_org: f64,
    pub dyn_edit: f64,
    pub volume: f64,
    pub pan: f64,
    pub spc_dyn: f64,
    pub pit_ana: i32,
    pub pit_org: i32,
    pub pit_edit: i32,
    pub formant: i32,
    pub pit_flg_org: i32,
    pub pit_flg_edit: i32,
    pub breathiness: i32,
    pub eq1: i32,
    pub eq2: i32,
    _pad: [i32; 8],
}

type H = *mut c_void;

struct Fns {
    get_version: unsafe extern "system" fn() -> i32,
    create: unsafe extern "system" fn(*mut H) -> i32,
    delete: unsafe extern "system" fn(H) -> i32,
    get_prj: unsafe extern "system" fn(H, *mut PrjInfo) -> i32,
    set_prj: unsafe extern "system" fn(H, *const PrjInfo) -> i32,
    add_item_ex: unsafe extern "system" fn(H, *const u8, *mut i32, i32, i32, u32) -> i32,
    get_item: unsafe extern "system" fn(H, i32, *mut ItemInfo) -> i32,
    set_item: unsafe extern "system" fn(H, i32, *const ItemInfo) -> i32,
    get_cp: unsafe extern "system" fn(H, i32, i32, *mut CpInfo) -> i32,
    set_cp: unsafe extern "system" fn(H, i32, i32, *const CpInfo) -> i32,
    get_tcp_num: unsafe extern "system" fn(H, i32, *mut i32) -> i32,
    get_tcp: unsafe extern "system" fn(H, i32, i32, *mut i32, *mut i32) -> i32,
    set_tcp: unsafe extern "system" fn(H, i32, i32, i32, i32) -> i32,
    add_tcp: unsafe extern "system" fn(H, i32, i32, i32) -> i32,
    save: unsafe extern "system" fn(H, *const u8) -> i32,
    export_wave: unsafe extern "system" fn(H, *const u8, i32, i32) -> i32,
}

pub struct VsLib {
    module: HMODULE,
    f: Fns,
}

unsafe impl Send for VsLib {}

fn err_name(code: i32) -> &'static str {
    match code {
        1 => "パラメータが不正です",
        2 => "プロジェクトファイルを開けません",
        3 => "プロジェクトファイルの形式が不正です",
        4 => "WAVE ファイルを開けません",
        5 => "WAVE ファイルの形式に対応していません",
        6 => "サンプリング周波数が一致しません",
        7 => "数が上限を超えました",
        8 => "メモリが足りません",
        _ => "不明なエラー",
    }
}

fn check(code: i32, what: &str) -> Result<()> {
    if code != 0 {
        bail!("VocalShifter ライブラリ: {what} に失敗しました（{}: {code}）", err_name(code));
    }
    Ok(())
}

/// Shift_JIS の NUL 終端文字列（vslib は ANSI のパスを受け取る）
fn sjis_path(p: &Path) -> Result<Vec<u8>> {
    let s = p.to_string_lossy();
    let (bytes, _, had_errors) = encoding_rs::SHIFT_JIS.encode(&s);
    if had_errors {
        bail!("VocalShifter で扱えない文字がパスに含まれています: {}", p.display());
    }
    let mut v = bytes.into_owned();
    v.push(0);
    Ok(v)
}

impl VsLib {
    pub fn load(path: &Path) -> Result<Self> {
        let wide: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
        let module = unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())) }.with_context(|| format!("{} を読み込めません", path.display()))?;
        macro_rules! sym {
            ($name:literal) => {{
                let p = unsafe { GetProcAddress(module, PCSTR(concat!($name, "\0").as_ptr())) };
                match p {
                    Some(p) => unsafe { std::mem::transmute(p) },
                    None => {
                        unsafe {
                            let _ = FreeLibrary(module);
                        }
                        bail!("vslib に {} がありません", $name);
                    }
                }
            }};
        }
        let f = Fns {
            get_version: sym!("VslibGetVersion"),
            create: sym!("VslibCreateProject"),
            delete: sym!("VslibDeleteProject"),
            get_prj: sym!("VslibGetProjectInfo"),
            set_prj: sym!("VslibSetProjectInfo"),
            add_item_ex: sym!("VslibAddItemEx"),
            get_item: sym!("VslibGetItemInfo"),
            set_item: sym!("VslibSetItemInfo"),
            get_cp: sym!("VslibGetCtrlPntInfoEx"),
            set_cp: sym!("VslibSetCtrlPntInfoEx"),
            get_tcp_num: sym!("VslibGetTimeCtrlPntNum"),
            get_tcp: sym!("VslibGetTimeCtrlPnt"),
            set_tcp: sym!("VslibSetTimeCtrlPnt"),
            add_tcp: sym!("VslibAddTimeCtrlPnt"),
            save: sym!("VslibSaveProject"),
            export_wave: sym!("VslibExportWaveFile"),
        };
        Ok(Self { module, f })
    }

    /// バージョン（1.54 なら 154）
    pub fn version(&self) -> i32 {
        unsafe { (self.f.get_version)() }
    }

    pub fn new_project(&self, samp_freq: i32) -> Result<Project<'_>> {
        let mut h: H = std::ptr::null_mut();
        check(unsafe { (self.f.create)(&mut h) }, "プロジェクトの作成")?;
        let p = Project { lib: self, h };
        let mut info: PrjInfo = unsafe { std::mem::zeroed() };
        check(unsafe { (self.f.get_prj)(h, &mut info) }, "プロジェクト情報の取得")?;
        info.samp_freq = samp_freq;
        check(unsafe { (self.f.set_prj)(h, &info) }, "プロジェクト情報の設定")?;
        Ok(p)
    }
}

impl Drop for VsLib {
    fn drop(&mut self) {
        unsafe {
            let _ = FreeLibrary(self.module);
        }
    }
}

pub struct Project<'a> {
    lib: &'a VsLib,
    h: H,
}

impl Project<'_> {
    /// 音声を追加（ピッチ解析 C1〜B7、VocalShifter 方式）
    pub fn add_item(&self, wav: &Path) -> Result<i32> {
        let p = sjis_path(wav)?;
        let mut item = -1;
        check(unsafe { (self.lib.f.add_item_ex)(self.h, p.as_ptr(), &mut item, 24, 84, 0) }, "音声の追加")?;
        Ok(item)
    }

    pub fn item_info(&self, item: i32) -> Result<ItemInfo> {
        let mut info: ItemInfo = unsafe { std::mem::zeroed() };
        check(unsafe { (self.lib.f.get_item)(self.h, item, &mut info) }, "アイテム情報の取得")?;
        Ok(info)
    }

    pub fn set_item_info(&self, item: i32, info: &ItemInfo) -> Result<()> {
        check(unsafe { (self.lib.f.set_item)(self.h, item, info) }, "アイテム情報の設定")
    }

    pub fn ctrl_point(&self, item: i32, n: i32) -> Result<CpInfo> {
        let mut cp = CpInfo::default();
        check(unsafe { (self.lib.f.get_cp)(self.h, item, n, &mut cp) }, "制御点の取得")?;
        Ok(cp)
    }

    pub fn set_ctrl_point(&self, item: i32, n: i32, cp: &CpInfo) -> Result<()> {
        check(unsafe { (self.lib.f.set_cp)(self.h, item, n, cp) }, "制御点の設定")
    }

    pub fn time_points(&self, item: i32) -> Result<Vec<(i32, i32)>> {
        let mut n = 0;
        check(unsafe { (self.lib.f.get_tcp_num)(self.h, item, &mut n) }, "タイミング制御点数の取得")?;
        let mut v = Vec::new();
        for i in 0..n {
            let (mut a, mut b) = (0, 0);
            check(unsafe { (self.lib.f.get_tcp)(self.h, item, i, &mut a, &mut b) }, "タイミング制御点の取得")?;
            v.push((a, b));
        }
        Ok(v)
    }

    pub fn set_time_point(&self, item: i32, index: i32, before: i32, after: i32) -> Result<()> {
        check(unsafe { (self.lib.f.set_tcp)(self.h, item, index, before, after) }, "タイミング制御点の設定")
    }

    pub fn add_time_point(&self, item: i32, before: i32, after: i32) -> Result<()> {
        check(unsafe { (self.lib.f.add_tcp)(self.h, item, before, after) }, "タイミング制御点の追加")
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let p = sjis_path(path)?;
        check(unsafe { (self.lib.f.save)(self.h, p.as_ptr()) }, "プロジェクトの保存")
    }

    pub fn export_wave(&self, path: &Path) -> Result<()> {
        let p = sjis_path(path)?;
        check(unsafe { (self.lib.f.export_wave)(self.h, p.as_ptr(), 16, 1) }, "WAVE の書き出し")
    }
}

impl Drop for Project<'_> {
    fn drop(&mut self) {
        unsafe {
            (self.lib.f.delete)(self.h);
        }
    }
}

pub fn midi_to_cent(m: f64) -> f64 {
    6000.0 + (m - 60.0) * 100.0
}
