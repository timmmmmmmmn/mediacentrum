//! Eén geluidsuitgang voor alles. Muziek, tv en Spotify leveren stereo-samples aan; hier zitten het
//! volume, de klok (waar het beeld op loopt) en de laatste samples voor de visualisatie.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub struct Audio {
    pub rate: u32,
    buf: Mutex<Buf>,
    volume: AtomicU32,
    pub muted: AtomicBool,
    paused: AtomicBool,
    owner: AtomicU64,
    sounds: Mutex<Vec<(Vec<f32>, usize)>>,
    recent: Mutex<VecDeque<f32>>,
    /// Eigen geluiden uit de map `geluiden`: klik, kies en terug.
    own: [Option<Vec<f32>>; 3],
}

#[derive(Default)]
struct Buf {
    q: VecDeque<f32>,
    /// Tijd (pts) die hoort bij het einde van de buffer.
    end: f64,
}

impl Audio {
    pub fn start(volume: f32, silent: bool) -> Arc<Audio> {
        let host = cpal::default_host();
        let dev = if silent { None } else { host.default_output_device() };
        let cfg = dev.as_ref().and_then(|d| d.default_output_config().ok());
        let rate = cfg.as_ref().map(|c| c.sample_rate().0).unwrap_or(48000);
        let a = Arc::new(Audio {
            rate,
            buf: Mutex::default(),
            volume: AtomicU32::new(volume.to_bits()),
            muted: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            owner: AtomicU64::new(0),
            sounds: Mutex::default(),
            recent: Mutex::new(VecDeque::from(vec![0.0; 4096])),
            own: ["klik", "kies", "terug"].map(|n| {
                let p = crate::store::sub("geluiden").join(format!("{n}.wav"));
                p.exists().then(|| crate::av::sound(&p.to_string_lossy(), rate)).flatten()
            }),
        });
        let b = a.clone();
        std::thread::spawn(move || {
            if let (Some(d), Some(c)) = (dev, cfg) {
                let ch = c.channels() as usize;
                let e = b.clone();
                let s = d.build_output_stream(&c.config(), move |out: &mut [f32], _: &cpal::OutputCallbackInfo| e.fill(out, ch), |e| eprintln!("geluid: {e}"), None);
                if let Ok(s) = s {
                    let _ = s.play();
                    loop {
                        std::thread::park();
                    }
                }
            }
            // Geen (of stille) uitgang: de klok loopt wel door.
            let mut tmp = vec![0.0; rate as usize / 100 * 2];
            let mut next = std::time::Instant::now();
            loop {
                b.fill(&mut tmp, 2);
                next += Duration::from_millis(10);
                std::thread::sleep(next.saturating_duration_since(std::time::Instant::now()));
            }
        });
        a
    }

    fn fill(&self, out: &mut [f32], ch: usize) {
        out.fill(0.0);
        // Het oor hoort volume niet lineair.
        let v = f32::from_bits(self.volume.load(Relaxed));
        let v = if self.muted.load(Relaxed) { 0.0 } else { v * v };
        if !self.paused.load(Relaxed) {
            let mut b = self.buf.lock().unwrap();
            let n = (b.q.len() / 2).min(out.len() / ch);
            let mut rec = self.recent.try_lock().ok();
            for f in 0..n {
                let (l, r) = (b.q.pop_front().unwrap(), b.q.pop_front().unwrap());
                if let Some(rec) = &mut rec {
                    rec.pop_front();
                    rec.push_back((l + r) * 0.5);
                }
                out[f * ch] = l * v;
                if ch > 1 {
                    out[f * ch + 1] = r * v;
                }
            }
        }
        let mut s = self.sounds.lock().unwrap();
        for (d, p) in s.iter_mut() {
            for f in out.chunks_mut(ch) {
                let Some(x) = d.get(*p) else { break };
                *p += 1;
                for c in f.iter_mut().take(2) {
                    *c = (*c + x * v).clamp(-1.0, 1.0);
                }
            }
        }
        s.retain(|(d, p)| *p < d.len());
    }

    /// Een nieuwe bron neemt het geluid over; wat er nog klaarstond vervalt.
    pub fn take(&self) -> u64 {
        let id = self.owner.fetch_add(1, Relaxed) + 1;
        self.flush();
        self.paused.store(false, Relaxed);
        id
    }
    pub fn owns(&self, id: u64) -> bool {
        self.owner.load(Relaxed) == id
    }
    pub fn flush(&self) {
        self.buf.lock().unwrap().q.clear();
    }
    pub fn pause(&self, p: bool) {
        self.paused.store(p, Relaxed);
    }
    /// Seconden geluid die klaarstaan.
    pub fn ahead(&self) -> f64 {
        self.buf.lock().unwrap().q.len() as f64 / 2.0 / self.rate as f64
    }
    pub fn push(&self, id: u64, s: &[f32], pts: Option<f64>) {
        if !self.owns(id) {
            return;
        }
        let mut b = self.buf.lock().unwrap();
        b.q.extend(s);
        let d = s.len() as f64 / 2.0 / self.rate as f64;
        b.end = pts.unwrap_or(b.end) + d;
    }
    /// Welke tijd er nu te horen is.
    pub fn clock(&self) -> f64 {
        let b = self.buf.lock().unwrap();
        b.end - b.q.len() as f64 / 2.0 / self.rate as f64
    }
    pub fn volume(&self) -> f32 {
        f32::from_bits(self.volume.load(Relaxed))
    }
    pub fn set_volume(&self, v: f32) {
        self.volume.store(v.clamp(0.0, 1.0).to_bits(), Relaxed);
        self.muted.store(false, Relaxed);
    }

    /// Korte menugeluidjes, zelf opgewekt.
    pub fn blip(&self, kind: Blip) {
        if let Some(d) = &self.own[match kind { Blip::Move => 0, Blip::Select => 1, Blip::Back => 2 }] {
            let mut s = self.sounds.lock().unwrap();
            if s.len() < 4 {
                s.push((d.clone(), 0));
            }
            return;
        }
        let r = self.rate as f32;
        let (f0, f1, len, vol) = match kind {
            Blip::Move => (1250.0, 900.0, 0.030, 0.055),
            Blip::Select => (620.0, 1180.0, 0.085, 0.09),
            Blip::Back => (980.0, 520.0, 0.085, 0.08),
        };
        let n = (len * r) as usize;
        let mut ph = 0.0f32;
        let d = (0..n)
            .map(|i| {
                let t = i as f32 / n as f32;
                ph += (f0 + (f1 - f0) * t) / r * std::f32::consts::TAU;
                (ph.sin() + 0.3 * (ph * 2.0).sin()) * vol * (1.0 - t).powi(3) * (t * 30.0).min(1.0)
            })
            .collect();
        let mut s = self.sounds.lock().unwrap();
        if s.len() < 4 {
            s.push((d, 0));
        }
    }

    /// Sterkte per frequentieband (0..1), van laag naar hoog.
    pub fn bands(&self, n: usize) -> Vec<f32> {
        const N: usize = 2048;
        let rec: Vec<f32> = self.recent.lock().unwrap().iter().skip(4096 - N).copied().collect();
        let mut re: Vec<f32> = rec.iter().enumerate().map(|(i, s)| s * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos())).collect();
        let mut im = vec![0.0f32; N];
        fft(&mut re, &mut im);
        (0..n)
            .map(|b| {
                let f = |k: usize| 2.0 * (420.0f32).powf(k as f32 / n as f32);
                let (a, z) = (f(b) as usize, (f(b + 1) as usize).max(f(b) as usize + 1).min(N / 2));
                let m = (a..z).map(|i| (re[i] * re[i] + im[i] * im[i]).sqrt()).fold(0.0, f32::max) / N as f32 * 4.0;
                ((20.0 * (m + 1e-6).log10() + 62.0 + b as f32 * 14.0 / n as f32) / 58.0).clamp(0.0, 1.0)
            })
            .collect()
    }
    pub fn wave(&self, n: usize) -> Vec<f32> {
        let rec = self.recent.lock().unwrap();
        (0..n).map(|i| rec[4096 - 1600 + i * 1600 / n]).collect()
    }
}

pub enum Blip {
    Move,
    Select,
    Back,
}

fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -std::f32::consts::TAU / len as f32;
        for i in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (ang * k as f32).sin_cos();
                let (a, b) = (i + k, i + k + len / 2);
                let (tr, ti) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
}
