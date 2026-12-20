//! 音声処理：WAV 入出力、ピッチ推定（YIN）、WSOLA によるタイムストレッチ

use anyhow::{bail, Result};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct Audio {
    pub sr: u32,
    pub data: Vec<f32>,
}

impl Audio {
    pub fn duration(&self) -> f64 {
        self.data.len() as f64 / self.sr as f64
    }
}

pub fn read_wav(path: &Path) -> Result<Audio> {
    let mut r = hound::WavReader::open(path)?;
    let spec = r.spec();
    let ch = spec.channels.max(1) as usize;
    let raw: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().collect::<Result<_, _>>()?,
        hound::SampleFormat::Int => {
            let scale = (1i64 << (spec.bits_per_sample - 1)) as f32;
            r.samples::<i32>().map(|s| s.map(|v| v as f32 / scale)).collect::<Result<_, _>>()?
        }
    };
    let data = if ch == 1 {
        raw
    } else {
        raw.chunks(ch).map(|c| c.iter().sum::<f32>() / ch as f32).collect()
    };
    Ok(Audio { sr: spec.sample_rate, data })
}

pub fn write_wav(path: &Path, a: &Audio) -> Result<()> {
    let spec = hound::WavSpec { channels: 1, sample_rate: a.sr, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut w = hound::WavWriter::create(path, spec)?;
    for &s in &a.data {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        w.write_sample(v)?;
    }
    w.finalize()?;
    Ok(())
}

/// ピッチ推定用に 16kHz 付近へ間引く
pub struct PitchAnalyzer {
    sr: f64,
    data: Vec<f32>,
}

impl PitchAnalyzer {
    pub fn new(a: &Audio) -> Self {
        let factor = ((a.sr as f64) / 16000.0).floor().max(1.0) as usize;
        if factor == 1 {
            return Self { sr: a.sr as f64, data: a.data.clone() };
        }
        // 移動平均でローパス → 間引き
        let mut out = Vec::with_capacity(a.data.len() / factor + 1);
        let mut i = 0;
        while i + factor <= a.data.len() {
            let lo = i.saturating_sub(factor / 2);
            let hi = (i + factor + factor / 2).min(a.data.len());
            let s: f32 = a.data[lo..hi].iter().sum();
            out.push(s / (hi - lo) as f32);
            i += factor;
        }
        Self { sr: a.sr as f64 / factor as f64, data: out }
    }

    /// YIN による 1 フレームの F0 推定
    fn yin(&self, center: usize, fmin: f64, fmax: f64) -> Option<f64> {
        let tau_max = (self.sr / fmin).ceil() as usize;
        let tau_min = (self.sr / fmax).floor().max(2.0) as usize;
        let w = (self.sr * 0.025) as usize;
        let start = center.checked_sub(w / 2)?;
        if start + w + tau_max >= self.data.len() {
            return None;
        }
        let x = &self.data[start..start + w + tau_max + 1];
        // 無音判定
        let energy: f32 = x[..w].iter().map(|v| v * v).sum::<f32>() / w as f32;
        if energy < 1e-6 {
            return None;
        }
        let mut d = vec![0f64; tau_max + 1];
        for tau in 1..=tau_max {
            let mut s = 0f64;
            for j in 0..w {
                let diff = (x[j] - x[j + tau]) as f64;
                s += diff * diff;
            }
            d[tau] = s;
        }
        // 累積平均正規化差分
        let mut cmnd = vec![1f64; tau_max + 1];
        let mut running = 0f64;
        for tau in 1..=tau_max {
            running += d[tau];
            cmnd[tau] = if running > 0.0 { d[tau] * tau as f64 / running } else { 1.0 };
        }
        let mut best: Option<usize> = None;
        let mut tau = tau_min;
        while tau < tau_max {
            if cmnd[tau] < 0.15 {
                while tau + 1 < tau_max && cmnd[tau + 1] < cmnd[tau] {
                    tau += 1;
                }
                best = Some(tau);
                break;
            }
            tau += 1;
        }
        let tau = match best {
            Some(t) => t,
            None => {
                // 閾値未満が無い場合は最小値（信頼度が低ければ捨てる）
                let (t, v) = (tau_min..tau_max).map(|t| (t, cmnd[t])).fold((0, f64::MAX), |a, b| if b.1 < a.1 { b } else { a });
                if v > 0.35 {
                    return None;
                }
                t
            }
        };
        // 放物線補間
        let t = if tau > 1 && tau + 1 <= tau_max {
            let (a, b, c) = (cmnd[tau - 1], cmnd[tau], cmnd[tau + 1]);
            let den = a - 2.0 * b + c;
            if den.abs() > 1e-12 { tau as f64 + 0.5 * (a - c) / den } else { tau as f64 }
        } else {
            tau as f64
        };
        Some(self.sr / t)
    }

    /// 区間 [t0, t1] (s) の F0 の中央値
    pub fn median_f0(&self, t0: f64, t1: f64, fmin: f64, fmax: f64) -> Option<f64> {
        if t1 <= t0 {
            return None;
        }
        let hop = (self.sr * 0.008).max(1.0) as usize;
        let s0 = (t0 * self.sr) as usize;
        let s1 = (t1 * self.sr) as usize;
        let mut v = Vec::new();
        let mut c = s0;
        while c <= s1 {
            if let Some(f) = self.yin(c, fmin, fmax) {
                v.push(f);
            }
            c += hop;
        }
        if v.is_empty() {
            return None;
        }
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        Some(v[v.len() / 2])
    }
}

/// 区分線形の時間写像（出力時刻 → 入力時刻）。範囲外は傾き 1 で延長。
#[derive(Debug, Clone)]
pub struct TimeMap {
    /// (dst, src) を dst 昇順で
    pub points: Vec<(f64, f64)>,
}

impl TimeMap {
    pub fn new(mut points: Vec<(f64, f64)>) -> Result<Self> {
        if points.is_empty() {
            bail!("time map is empty");
        }
        points.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        // 単調増加を保証
        let mut out: Vec<(f64, f64)> = Vec::new();
        for p in points {
            if let Some(last) = out.last() {
                if p.0 <= last.0 + 1e-4 || p.1 <= last.1 + 1e-4 {
                    continue;
                }
            }
            out.push(p);
        }
        Ok(Self { points: out })
    }

    pub fn src_at(&self, dst: f64) -> f64 {
        let p = &self.points;
        if dst <= p[0].0 {
            return p[0].1 - (p[0].0 - dst);
        }
        let last = p[p.len() - 1];
        if dst >= last.0 {
            return last.1 + (dst - last.0);
        }
        let i = p.partition_point(|q| q.0 <= dst);
        let (a, b) = (p[i - 1], p[i]);
        a.1 + (dst - a.0) * (b.1 - a.1) / (b.0 - a.0)
    }
}

/// WSOLA タイムストレッチ。出力 [out_start, out_end) (s) を生成する。
pub fn wsola(src: &[f32], sr: u32, map: &TimeMap, out_start: f64, out_end: f64) -> Vec<f32> {
    let srf = sr as f64;
    let frame = ((srf * 0.03) as usize).max(64) & !1;
    let hop = frame / 2;
    let tol = (srf * 0.006) as isize;
    let n_out = ((out_end - out_start) * srf).max(0.0) as usize;
    let mut out = vec![0f32; n_out + frame];
    let win: Vec<f32> = (0..frame)
        .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / frame as f32).cos())
        .collect();
    let get = |i: isize| -> f32 {
        if i < 0 || i as usize >= src.len() {
            0.0
        } else {
            src[i as usize]
        }
    };
    let mut prev_src: Option<isize> = None;
    let mut o = 0usize;
    while o < n_out {
        let t_out = out_start + (o + hop) as f64 / srf;
        let ideal = (map.src_at(t_out) * srf) as isize - hop as isize;
        let pos = match prev_src {
            None => ideal,
            Some(ps) => {
                let natural = ps + hop as isize;
                if (natural - ideal).abs() <= 1 {
                    natural
                } else {
                    // 自然な続き(natural)と最も似ている候補を ideal±tol から探す
                    let mut best = ideal;
                    let mut best_score = f32::MIN;
                    let step = 2isize;
                    let mut d = -tol;
                    while d <= tol {
                        let cand = ideal + d;
                        let mut s = 0f32;
                        let mut j = 0isize;
                        while (j as usize) < frame {
                            s += get(cand + j) * get(natural + j);
                            j += 4;
                        }
                        if s > best_score {
                            best_score = s;
                            best = cand;
                        }
                        d += step;
                    }
                    best
                }
            }
        };
        for j in 0..frame {
            out[o + j] += win[j] * get(pos + j as isize);
        }
        prev_src = Some(pos);
        o += hop;
    }
    out.truncate(n_out);
    out
}
