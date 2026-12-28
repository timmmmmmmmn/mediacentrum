//! Afspelen van bestanden en streams met FFmpeg (via native/av.c), met het geluid als klok.

use crate::audio::Audio;
use std::collections::VecDeque;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[repr(C)]
struct Out {
    kind: c_int,
    pts: f64,
    dur: f64,
    data: [*const u8; 3],
    stride: [c_int; 3],
    width: c_int,
    height: c_int,
    format: c_int,
    full_range: c_int,
    matrix: c_int,
    samples: *const f32,
    nsamples: c_int,
    text: *const c_char,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Info {
    pub duration: f64,
    pub has_video: c_int,
    pub has_audio: c_int,
    pub width: c_int,
    pub height: c_int,
    pub rotation: c_int,
    pub audio_tracks: c_int,
    pub sub_tracks: c_int,
    pub seekable: c_int,
    pub has_cover: c_int,
    pub sar: f64,
}
unsafe extern "C" {
    fn mc_open(url: *const c_char, ua: *const c_char, headers: *const c_char, want_video: c_int, hw: c_int, rate: c_int, abort: *const AtomicI32, err: *mut c_char, errlen: c_int) -> *mut c_void;
    fn mc_info(a: *mut c_void, i: *mut Info);
    fn mc_tag(a: *mut c_void, k: *const c_char) -> *const c_char;
    fn mc_cover(a: *mut c_void, d: *mut *const u8) -> c_int;
    fn mc_read(a: *mut c_void, o: *mut Out) -> c_int;
    fn mc_seek(a: *mut c_void, t: f64) -> c_int;
    fn mc_close(a: *mut c_void);
    fn mc_thumb(a: *mut c_void, maxw: c_int, out: *mut u8, w: *mut c_int, h: *mut c_int) -> c_int;
    fn mc_rec_start(a: *mut c_void, path: *const c_char, title: *const c_char) -> c_int;
    fn mc_rec_stop(a: *mut c_void);
    fn mc_next_audio(a: *mut c_void, name: *mut c_char, n: c_int);
    fn mc_next_sub(a: *mut c_void, name: *mut c_char, n: c_int);
    fn mc_rs_new(i: c_int, o: c_int) -> *mut c_void;
    fn mc_rs_run(s: *mut c_void, i: *const f32, n: c_int, o: *mut f32, cap: c_int) -> c_int;
}

pub const UA: &str = "IPTIMTV/1.0";
/// Sommige aanbieders weigeren onbekende spelers; dan melden we ons als VLC (net als de keuze in IPTIMTV).
const UA2: &str = "VLC/3.0.21 LibVLC/3.0.21";

/// Wie nu een webstream open heeft. Een nieuwe wacht even tot de vorige dicht is, want veel
/// aanbieders staan maar één verbinding toe.
static LINE: Mutex<()> = Mutex::new(());

/// Dezelfde stream in het andere formaat: ts wordt m3u8 en andersom.
fn other_format(url: &str) -> Option<String> {
    let (p, q) = url.split_once('?').map(|(a, b)| (a, format!("?{b}"))).unwrap_or((url, String::new()));
    if !p.contains("/live/") {
        return None;
    }
    p.strip_suffix(".ts").map(|b| format!("{b}.m3u8{q}")).or_else(|| p.strip_suffix(".m3u8").map(|b| format!("{b}.ts{q}")))
}
/// Alle manieren om iets te openen, de gewone eerst.
fn ways(url: &str) -> Vec<(String, &'static str)> {
    let mut v = vec![(url.to_string(), UA)];
    if url.starts_with("http") {
        let o = other_format(url);
        v.extend(o.clone().map(|o| (o, UA)));
        v.push((url.into(), UA2));
        v.extend(o.map(|o| (o, UA2)));
    }
    v
}
/// De foutmelding van FFmpeg in gewone taal.
fn plain(e: &str, web: bool) -> String {
    let has = |l: &[&str]| l.iter().any(|x| e.contains(x));
    let t = if has(&["401"]) {
        "De aanbieder accepteert je login niet."
    } else if has(&["403"]) {
        "De aanbieder weigert de verbinding. Misschien kijkt er al iemand met dit abonnement."
    } else if has(&["404"]) {
        "Dit staat niet meer bij de aanbieder."
    } else if has(&["5XX", "4XX", "429"]) {
        "De aanbieder heeft een storing of is te druk."
    } else if has(&["No such file"]) {
        "Het bestand is er niet meer."
    } else if has(&["Permission denied"]) {
        "Het Mediacentrum mag dit bestand niet lezen."
    } else if has(&["Invalid data", "End of file"]) {
        if web { "De aanbieder stuurt geen beeld of geluid." } else { "Het bestand is beschadigd of geen video of muziek." }
    } else if web {
        "Er is geen verbinding met de aanbieder."
    } else {
        ""
    };
    if t.is_empty() { e.into() } else { format!("{t} ({e})") }
}

/// Een geopend bestand of stream (nog zonder afspeelthread).
pub struct Media {
    p: *mut c_void,
    abort: Arc<AtomicI32>,
}
unsafe impl Send for Media {}
impl Drop for Media {
    fn drop(&mut self) {
        unsafe { mc_close(self.p) }
    }
}
fn cs(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap()
}
impl Media {
    pub fn open(url: &str, headers: &str, video: bool, hw: bool, rate: u32, abort: Arc<AtomicI32>) -> Result<Media, String> {
        Media::open_as(url, UA, headers, video, hw, rate, abort)
    }
    pub fn open_as(url: &str, ua: &str, headers: &str, video: bool, hw: bool, rate: u32, abort: Arc<AtomicI32>) -> Result<Media, String> {
        let mut err = [0 as c_char; 200];
        let p = unsafe { mc_open(cs(url).as_ptr(), cs(ua).as_ptr(), cs(headers).as_ptr(), video as c_int, hw as c_int, rate as c_int, Arc::as_ptr(&abort), err.as_mut_ptr(), 200) };
        if p.is_null() {
            return Err(unsafe { CStr::from_ptr(err.as_ptr()) }.to_string_lossy().into_owned());
        }
        Ok(Media { p, abort })
    }
    /// Alleen kijken wat het is (labels, hoes, lengte).
    pub fn probe(path: &str) -> Option<Media> {
        Media::open(path, "", false, false, 0, Arc::default()).ok()
    }
    pub fn info(&self) -> Info {
        let mut i = Info::default();
        unsafe { mc_info(self.p, &mut i) };
        i
    }
    pub fn tag(&self, k: &str) -> Option<String> {
        let t = unsafe { mc_tag(self.p, cs(k).as_ptr()) };
        if t.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(t) }.to_string_lossy().trim().to_string();
        (!s.is_empty()).then_some(s)
    }
    pub fn cover(&self) -> Option<Vec<u8>> {
        let mut d = std::ptr::null();
        let n = unsafe { mc_cover(self.p, &mut d) };
        (n > 0).then(|| unsafe { std::slice::from_raw_parts(d, n as usize) }.to_vec())
    }
    pub fn thumb(path: &str, headers: &str, max: u32) -> Option<(u32, u32, Vec<u8>)> {
        let m = Media::open(path, headers, true, false, 0, Arc::default()).ok()?;
        let mut out = vec![0u8; (max * max * 4) as usize + 64];
        let (mut w, mut h) = (0, 0);
        if unsafe { mc_thumb(m.p, max as c_int, out.as_mut_ptr(), &mut w, &mut h) } == 0 {
            return None;
        }
        out.truncate((w * h * 4) as usize);
        let rot = m.info().rotation;
        let (w, h) = (w as u32, h as u32);
        if rot == 0 {
            return Some((w, h, out));
        }
        let i = image::RgbaImage::from_raw(w, h, out)?;
        let i = match rot {
            90 => image::imageops::rotate90(&i),
            180 => image::imageops::rotate180(&i),
            _ => image::imageops::rotate270(&i),
        };
        Some((i.width(), i.height(), i.into_raw()))
    }
}

pub struct Resampler(*mut c_void, Vec<f32>);
unsafe impl Send for Resampler {}
impl Resampler {
    pub fn new(i: u32, o: u32) -> Resampler {
        Resampler(unsafe { mc_rs_new(i as c_int, o as c_int) }, vec![])
    }
    pub fn run(&mut self, d: &[f32]) -> &[f32] {
        let n = d.len() / 2;
        let cap = n * 5 + 256;
        self.1.resize(cap * 2, 0.0);
        let k = if self.0.is_null() { 0 } else { unsafe { mc_rs_run(self.0, d.as_ptr(), n as c_int, self.1.as_mut_ptr(), cap as c_int) } };
        &self.1[..k.max(0) as usize * 2]
    }
}

pub struct Frame {
    pub pts: f64,
    pub w: u32,
    pub h: u32,
    pub format: i32,
    pub matrix: i32,
    pub full: bool,
    pub stride: [u32; 3],
    pub planes: [Vec<u8>; 3],
}

#[derive(Default)]
struct Shared {
    frames: VecDeque<Frame>,
    subs: VecDeque<(f64, f64, String)>,
    info: Info,
    opened: bool,
    /// Deze poging kreeg de stream open.
    fresh: bool,
    error: Option<String>,
    ended: bool,
    seek: Option<f64>,
    /// Voor beeld zonder geluid: wanneer begon wat.
    wall: Option<(Instant, f64)>,
    note: Option<String>,
    want_audio: bool,
    want_sub: bool,
    rec: Option<Option<(String, String)>>,
    recording: bool,
    has_sound: bool,
}

/// Speelt één ding af op een eigen thread.
pub struct AvPlayer {
    s: Arc<Mutex<Shared>>,
    abort: Arc<AtomicI32>,
    paused: Arc<AtomicBool>,
    audio: Arc<Audio>,
    id: u64,
    pub live: bool,
}

impl AvPlayer {
    pub fn play(audio: &Arc<Audio>, url: &str, headers: &str, video: bool, live: bool, at: f64) -> AvPlayer {
        let id = audio.take();
        let s: Arc<Mutex<Shared>> = Arc::default();
        let abort: Arc<AtomicI32> = Arc::default();
        let paused = Arc::new(AtomicBool::new(false));
        let p = AvPlayer { s: s.clone(), abort: abort.clone(), paused: paused.clone(), audio: audio.clone(), id, live };
        let (url, headers, audio) = (url.to_string(), headers.to_string(), audio.clone());
        std::thread::spawn(move || {
            let web = url.starts_with("http");
            // Even wachten tot de vorige stream dicht is, maar nooit lang.
            let mut line = None;
            let since = Instant::now();
            while web && line.is_none() && since.elapsed().as_secs() < 4 && abort.load(Relaxed) == 0 {
                line = LINE.try_lock().ok();
                if line.is_none() {
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
            let ways = ways(&url);
            let (mut way, mut first) = (0, None::<String>);
            let mut tries = 0;
            let mut at = at;
            loop {
                let began = Instant::now();
                s.lock().unwrap().fresh = false;
                let r = run(&ways[way].0, ways[way].1, &headers, video, at, &s, &abort, &paused, &audio, id);
                let fresh = s.lock().unwrap().fresh;
                if let (Err(e), 0) = (&r, abort.load(Relaxed)) {
                    crate::logboek::write(&format!("afspelen, manier {}: {e}", way + 1));
                    first.get_or_insert(e.clone());
                }
                // Niet open gekregen: eerst de andere manieren, tenzij de server gewoon niet reageert.
                if !fresh && r.is_err() && abort.load(Relaxed) == 0 && way + 1 < ways.len() && began.elapsed().as_secs() < 10 {
                    way += 1;
                    std::thread::sleep(Duration::from_millis(250));
                    continue;
                }
                if !fresh {
                    way = 0;
                }
                if began.elapsed().as_secs() > 30 && fresh {
                    tries = 0;
                }
                if abort.load(Relaxed) != 0 {
                    return;
                }
                // Een live zender die wegvalt: een paar keer opnieuw proberen.
                if live && tries < if fresh || s.lock().unwrap().opened { 5 } else { 1 } {
                    tries += 1;
                    at = 0.0;
                    s.lock().unwrap().ended = false;
                    std::thread::sleep(Duration::from_millis(400 * tries));
                    continue;
                }
                let mut g = s.lock().unwrap();
                match r {
                    Err(e) if !g.opened => g.error = Some(plain(first.as_deref().unwrap_or(&e), web)),
                    _ => g.ended = true,
                }
                return;
            }
        });
        p
    }
    pub fn opened(&self) -> bool {
        self.s.lock().unwrap().opened
    }
    pub fn info(&self) -> Info {
        self.s.lock().unwrap().info
    }
    pub fn error(&self) -> Option<String> {
        self.s.lock().unwrap().error.clone()
    }
    /// Alles gelezen én uitgespeeld.
    pub fn ended(&self) -> bool {
        let g = self.s.lock().unwrap();
        g.ended && g.frames.is_empty() && (!self.audio.owns(self.id) || self.audio.ahead() < 0.05)
    }
    fn clock(&self, g: &Shared) -> f64 {
        if g.has_sound {
            self.audio.clock()
        } else {
            match g.wall {
                Some((t, p)) if !self.paused.load(Relaxed) => p + t.elapsed().as_secs_f64(),
                Some((_, p)) => p,
                None => 0.0,
            }
        }
    }
    pub fn pos(&self) -> f64 {
        let g = self.s.lock().unwrap();
        g.seek.unwrap_or_else(|| self.clock(&g)).max(0.0)
    }
    /// Het beeld dat nu te zien hoort te zijn (als er een nieuw is).
    pub fn frame(&self) -> Option<Frame> {
        let mut g = self.s.lock().unwrap();
        if g.wall.is_none() && !g.has_sound {
            let p = g.frames.front()?.pts;
            g.wall = Some((Instant::now(), p));
        }
        let now = self.clock(&g);
        let mut f = None;
        while g.frames.front().is_some_and(|x| x.pts <= now + 0.004 || x.pts > now + 8.0) {
            f = g.frames.pop_front();
        }
        f
    }
    pub fn subtitle(&self) -> Option<String> {
        let mut g = self.s.lock().unwrap();
        let now = self.clock(&g);
        g.subs.retain(|s| s.1 > now && s.0 < now + 120.0);
        g.subs.iter().rev().find(|s| s.0 <= now).map(|s| s.2.clone())
    }
    pub fn buffering(&self) -> bool {
        let g = self.s.lock().unwrap();
        !g.ended && g.error.is_none() && (!g.opened || g.seek.is_some() || (g.has_sound && !self.paused() && self.audio.ahead() < 0.02))
    }
    pub fn paused(&self) -> bool {
        self.paused.load(Relaxed)
    }
    pub fn pause(&self, p: bool) {
        let mut g = self.s.lock().unwrap();
        let at = self.clock(&g);
        if g.wall.is_some() {
            g.wall = Some((Instant::now(), at));
        }
        self.paused.store(p, Relaxed);
        if self.audio.owns(self.id) {
            self.audio.pause(p);
        }
    }
    pub fn seek(&self, t: f64) {
        self.s.lock().unwrap().seek = Some(t.max(0.0));
    }
    pub fn next_audio(&self) {
        self.s.lock().unwrap().want_audio = true;
    }
    pub fn next_sub(&self) {
        self.s.lock().unwrap().want_sub = true;
    }
    pub fn note(&self) -> Option<String> {
        self.s.lock().unwrap().note.take()
    }
    pub fn record(&self, to: Option<(String, String)>) {
        self.s.lock().unwrap().rec = Some(to);
    }
    pub fn recording(&self) -> bool {
        self.s.lock().unwrap().recording
    }
}
impl Drop for AvPlayer {
    fn drop(&mut self) {
        self.abort.store(1, Relaxed);
        if self.audio.owns(self.id) {
            self.audio.flush();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run(url: &str, ua: &str, headers: &str, video: bool, at: f64, s: &Mutex<Shared>, abort: &Arc<AtomicI32>, paused: &AtomicBool, audio: &Audio, id: u64) -> Result<(), String> {
    let m = Media::open_as(url, ua, headers, video, true, audio.rate, abort.clone())?;
    {
        let mut g = s.lock().unwrap();
        g.info = m.info();
        g.opened = true;
        g.fresh = true;
        g.has_sound = g.info.has_audio != 0;
        g.frames.clear();
        g.wall = None;
        g.recording = false;
    }
    // De klok hoort bij dit stuk, niet bij wat er hiervoor speelde.
    audio.push(id, &[], Some(at));
    if at > 1.0 {
        unsafe { mc_seek(m.p, at) };
    }
    let mut skip = at;
    let mut out: Out = unsafe { std::mem::zeroed() };
    let mut fails = 0;
    let mut done = false;
    loop {
        // Opdrachten van het scherm, en wachten als er genoeg klaarstaat.
        loop {
            if m.abort.load(Relaxed) != 0 {
                return Ok(());
            }
            let mut g = s.lock().unwrap();
            if let Some(t) = g.seek {
                drop(g);
                unsafe { mc_seek(m.p, t) };
                g = s.lock().unwrap();
                g.frames.clear();
                g.subs.clear();
                g.wall = None;
                g.ended = false;
                if audio.owns(id) {
                    audio.flush();
                }
                audio.push(id, &[], Some(t));
                if g.seek == Some(t) {
                    g.seek = None;
                }
                skip = t;
                done = false;
            }
            if std::mem::take(&mut g.want_audio) {
                let mut n = [0 as c_char; 120];
                unsafe { mc_next_audio(m.p, n.as_mut_ptr(), 120) };
                g.note = Some(format!("Geluidsspoor: {}", unsafe { CStr::from_ptr(n.as_ptr()) }.to_string_lossy()));
            }
            if std::mem::take(&mut g.want_sub) {
                let mut n = [0 as c_char; 120];
                unsafe { mc_next_sub(m.p, n.as_mut_ptr(), 120) };
                g.subs.clear();
                g.note = Some(format!("Ondertiteling: {}", unsafe { CStr::from_ptr(n.as_ptr()) }.to_string_lossy()));
            }
            match g.rec.take() {
                Some(Some((path, title))) => g.recording = unsafe { mc_rec_start(m.p, cs(&path).as_ptr(), cs(&title).as_ptr()) } == 0,
                Some(None) => {
                    unsafe { mc_rec_stop(m.p) };
                    g.recording = false;
                }
                None => {}
            }
            let sound = if g.has_sound { audio.ahead() } else { 9.0 };
            let (n, shown) = (g.frames.len(), video && g.info.has_video != 0);
            let full = if shown { (n >= 10 && sound > 0.25) || n >= 60 } else { sound > 1.5 };
            // Tijdens opnemen niet stilvallen als er gepauzeerd is: anders mist de opname een stuk.
            let hold = paused.load(Relaxed) && g.recording;
            if !done && (!full || hold) {
                if hold && full {
                    g.frames.pop_front();
                }
                break;
            }
            if done {
                g.ended = true;
            }
            drop(g);
            std::thread::sleep(Duration::from_millis(4));
        }
        let r = unsafe { mc_read(m.p, &mut out) };
        if r == 0 {
            s.lock().unwrap().ended = true;
            if m.info().seekable == 0 {
                return Ok(());
            }
            done = true;
            continue;
        }
        if r < 0 {
            fails += 1;
            if fails > 20 {
                return Err("de stream valt weg".into());
            }
            std::thread::sleep(Duration::from_millis(50));
            continue;
        }
        fails = 0;
        if r != 1 {
            continue;
        }
        match out.kind {
            1 if out.pts >= skip - 0.05 || out.pts < 0.0 => {
                let copy = |i: usize, h: usize| {
                    if out.data[i].is_null() || out.stride[i] <= 0 { vec![] } else { unsafe { std::slice::from_raw_parts(out.data[i], out.stride[i] as usize * h) }.to_vec() }
                };
                let (h, ch) = (out.height as usize, (out.height as usize).div_ceil(2));
                let f = Frame {
                    pts: out.pts,
                    w: out.width as u32,
                    h: out.height as u32,
                    format: out.format,
                    matrix: out.matrix,
                    full: out.full_range != 0,
                    stride: out.stride.map(|x| x.max(0) as u32),
                    planes: [copy(0, h), copy(1, ch), if out.format == 1 { vec![] } else { copy(2, ch) }],
                };
                s.lock().unwrap().frames.push_back(f);
            }
            2 if out.pts >= skip - 0.05 || out.pts < 0.0 => {
                let d = unsafe { std::slice::from_raw_parts(out.samples, out.nsamples as usize * 2) };
                audio.push(id, d, (out.pts >= 0.0).then_some(out.pts));
            }
            3 => {
                let t = unsafe { CStr::from_ptr(out.text) }.to_string_lossy().into_owned();
                s.lock().unwrap().subs.push_back((out.pts, out.pts + out.dur, t));
            }
            _ => {}
        }
    }
}

/// Een zender opnemen zonder ernaar te kijken, tot `until` (unix-tijd) of tot `stop`.
pub fn record(url: &str, path: &str, title: &str, until: i64, stop: Arc<AtomicI32>) -> Result<(), String> {
    let m = Media::open(url, "", false, false, 0, stop.clone())?;
    if unsafe { mc_rec_start(m.p, cs(path).as_ptr(), cs(title).as_ptr()) } != 0 {
        return Err("kan het bestand niet maken".into());
    }
    let mut out: Out = unsafe { std::mem::zeroed() };
    let mut fails = 0;
    while stop.load(Relaxed) == 0 && chrono::Local::now().timestamp() < until {
        match unsafe { mc_read(m.p, &mut out) } {
            0 => break,
            x if x < 0 => {
                fails += 1;
                if fails > 50 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            _ => fails = 0,
        }
    }
    unsafe { mc_rec_stop(m.p) };
    Ok(())
}

/// Een kort geluidsbestand helemaal inlezen, als mono (voor de menugeluiden).
pub fn sound(path: &str, rate: u32) -> Option<Vec<f32>> {
    let m = Media::open(path, "", false, false, rate, Arc::default()).ok()?;
    let mut out: Out = unsafe { std::mem::zeroed() };
    let mut v = vec![];
    while v.len() < rate as usize * 3 {
        match unsafe { mc_read(m.p, &mut out) } {
            1 if out.kind == 2 => v.extend(unsafe { std::slice::from_raw_parts(out.samples, out.nsamples as usize * 2) }.chunks(2).map(|c| (c[0] + c[1]) * 0.5)),
            x if x <= 0 => break,
            _ => {}
        }
    }
    (!v.is_empty()).then_some(v)
}

/// `--proef-stream adres`: opent en speelt een stream vier tellen, zonder geluid.
pub fn probe(urls: &[String]) -> bool {
    let audio = Audio::start(0.0, true);
    let mut ok = true;
    for (n, u) in urls.iter().enumerate() {
        let t = Instant::now();
        let p = AvPlayer::play(&audio, u, "", true, u.contains("/live/"), 0.0);
        let mut frames = 0;
        while t.elapsed().as_secs() < 25 && p.error().is_none() && !p.ended() && p.pos() < 4.0 {
            frames += p.frame().is_some() as u32;
            std::thread::sleep(Duration::from_millis(5));
        }
        let i = p.info();
        let good = p.error().is_none() && (frames > 20 || i.has_video == 0 && p.pos() > 1.0);
        ok &= good;
        crate::logboek::write(&format!("proef {}: {} · {frames} beelden, {:.1} s in {:.1} s {}", n + 1, if good { "goed" } else { "FOUT" }, p.pos(), t.elapsed().as_secs_f32(), p.error().unwrap_or_default()));
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formats() {
        assert_eq!(other_format("http://a/live/u/p/1.ts").as_deref(), Some("http://a/live/u/p/1.m3u8"));
        assert_eq!(other_format("http://a/live/u/p/1.m3u8?x=1").as_deref(), Some("http://a/live/u/p/1.ts?x=1"));
        assert_eq!(other_format("http://a/movie/u/p/1.mp4"), None);
        assert_eq!(ways("/tmp/a.mp4").len(), 1);
        assert_eq!(ways("http://a/live/u/p/1.ts").len(), 4);
    }
}
