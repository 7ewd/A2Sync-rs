//! 伴奏音源とのミックス（まるごと 1 本の WAV を作る）

use crate::audio::Audio;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct MixSettings {
    /// 伴奏音源（空なら歌声のみ）
    pub inst_path: PathBuf,
    /// 伴奏の音量 (dB)
    pub inst_gain_db: f32,
    /// 歌声の音量 (dB)
    pub vocal_gain_db: f32,
    /// 伴奏の開始位置のずれ (ms)。正の値で伴奏を後ろへずらす
    pub inst_offset_ms: f32,
}

impl Default for MixSettings {
    fn default() -> Self {
        Self { inst_path: PathBuf::new(), inst_gain_db: -4.0, vocal_gain_db: 0.0, inst_offset_ms: 0.0 }
    }
}

impl MixSettings {
    pub fn enabled(&self) -> bool {
        !self.inst_path.as_os_str().is_empty()
    }
}

pub const INST_EXTENSIONS: &[&str] = &["wav", "mp3", "flac", "ogg", "m4a", "aac", "aif", "aiff"];

#[derive(Debug, Clone)]
pub struct Stereo {
    pub sr: u32,
    pub l: Vec<f32>,
    pub r: Vec<f32>,
}

impl Stereo {
    pub fn duration(&self) -> f64 {
        self.l.len() as f64 / self.sr as f64
    }
}

#[derive(Debug, Clone, Default)]
pub struct MixReport {
    pub path: PathBuf,
    pub duration_s: f64,
    pub sample_rate: u32,
    /// クリップ回避のために下げた量 (dB)。0 なら調整なし
    pub reduced_db: f32,
}

/// wav / mp3 / flac / ogg / m4a などを読み込む
pub fn decode_audio(path: &Path) -> Result<Stereo> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
    use symphonia::core::errors::Error;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    let file = std::fs::File::open(path).with_context(|| format!("{} を開けません", path.display()))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .context("音声ファイルの形式を判別できません")?;
    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .context("音声トラックがありません")?;
    let track_id = track.id;
    let mut sr = track.codec_params.sample_rate.unwrap_or(0);
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .context("この音声形式には対応していません")?;
    let (mut l, mut r) = (Vec::new(), Vec::new());
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(Error::ResetRequired) => break,
            Err(e) => return Err(e).context("音声の読み込みに失敗しました"),
        };
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(buf) => {
                let spec = *buf.spec();
                if sr == 0 {
                    sr = spec.rate;
                }
                let ch = spec.channels.count().max(1);
                let mut sb = SampleBuffer::<f32>::new(buf.capacity() as u64, spec);
                sb.copy_interleaved_ref(buf);
                for frame in sb.samples().chunks(ch) {
                    l.push(frame[0]);
                    r.push(if ch > 1 { frame[1] } else { frame[0] });
                }
            }
            Err(Error::DecodeError(_)) => continue,
            Err(e) => return Err(e).context("音声のデコードに失敗しました"),
        }
    }
    if l.is_empty() || sr == 0 {
        bail!("音声データが空です: {}", path.display());
    }
    Ok(Stereo { sr, l, r })
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 {
        1.0
    } else {
        let px = std::f64::consts::PI * x;
        px.sin() / px
    }
}

/// 窓付き sinc（Lanczos）によるサンプリング周波数変換
pub fn resample(x: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || x.is_empty() {
        return x.to_vec();
    }
    let ratio = to as f64 / from as f64;
    let cutoff = ratio.min(1.0);
    let taps = 16.0;
    let half = (taps / cutoff).ceil() as isize;
    let n_out = (x.len() as f64 * ratio).round() as usize;
    let mut out = Vec::with_capacity(n_out);
    for i in 0..n_out {
        let t = i as f64 / ratio;
        let c = t.floor() as isize;
        let mut acc = 0.0f64;
        let mut wsum = 0.0f64;
        for k in (c - half + 1)..=(c + half) {
            if k < 0 || k as usize >= x.len() {
                continue;
            }
            let d = t - k as f64;
            let w = cutoff * sinc(cutoff * d) * sinc(d / half as f64);
            acc += x[k as usize] as f64 * w;
            wsum += w;
        }
        out.push(if wsum.abs() > 1e-9 { (acc / wsum) as f32 } else { 0.0 });
    }
    out
}

fn db_to_lin(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// 歌声と伴奏を重ねる（出力は伴奏のサンプリング周波数）
pub fn mix(vocal: &Audio, inst: &Stereo, ms: &MixSettings) -> (Stereo, f32) {
    let sr = inst.sr;
    let v = resample(&vocal.data, vocal.sr, sr);
    let gv = db_to_lin(ms.vocal_gain_db);
    let gi = db_to_lin(ms.inst_gain_db);
    let off = (ms.inst_offset_ms as f64 / 1000.0 * sr as f64).round() as i64;
    let inst_end = inst.l.len() as i64 + off;
    let len = (v.len() as i64).max(inst_end).max(0) as usize;
    let mut l = vec![0f32; len];
    let mut r = vec![0f32; len];
    for i in 0..len {
        let vs = v.get(i).copied().unwrap_or(0.0) * gv;
        let j = i as i64 - off;
        let (il, ir) = if j >= 0 && (j as usize) < inst.l.len() { (inst.l[j as usize] * gi, inst.r[j as usize] * gi) } else { (0.0, 0.0) };
        l[i] = vs + il;
        r[i] = vs + ir;
    }
    let peak = l.iter().chain(r.iter()).fold(0f32, |a, &b| a.max(b.abs()));
    let mut reduced = 0.0;
    if peak > 0.999 {
        let g = 0.98 / peak;
        l.iter_mut().for_each(|x| *x *= g);
        r.iter_mut().for_each(|x| *x *= g);
        reduced = -20.0 * g.log10();
    }
    (Stereo { sr, l, r }, reduced)
}

pub fn write_stereo_wav(path: &Path, s: &Stereo) -> Result<()> {
    let spec = hound::WavSpec { channels: 2, sample_rate: s.sr, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut w = hound::WavWriter::create(path, spec)?;
    for (a, b) in s.l.iter().zip(&s.r) {
        w.write_sample((a.clamp(-1.0, 1.0) * 32767.0).round() as i16)?;
        w.write_sample((b.clamp(-1.0, 1.0) * 32767.0).round() as i16)?;
    }
    w.finalize()?;
    Ok(())
}

/// 書き出し済みの歌声 WAV と伴奏をミックスして保存する
pub fn mix_files(vocal_wav: &Path, ms: &MixSettings, out: &Path) -> Result<MixReport> {
    let vocal = crate::audio::read_wav(vocal_wav)?;
    let inst = decode_audio(&ms.inst_path)?;
    let (st, reduced) = mix(&vocal, &inst, ms);
    write_stereo_wav(out, &st)?;
    Ok(MixReport { path: out.to_path_buf(), duration_s: st.duration(), sample_rate: st.sr, reduced_db: reduced })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resample_sine_keeps_frequency() {
        let sr_in = 48000;
        let x: Vec<f32> = (0..4800).map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / sr_in as f32).sin()).collect();
        let y = resample(&x, sr_in, 44100);
        assert_eq!(y.len(), 4410);
        // 中央付近の振幅が保たれている
        let peak = y[1000..3000].iter().fold(0f32, |a, &b| a.max(b.abs()));
        assert!((peak - 1.0).abs() < 0.05, "peak {peak}");
    }
}
