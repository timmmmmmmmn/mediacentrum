//! Beeld: films, video's, opnamen en live-tv. Ga je terug naar het menu, dan speelt het
//! achter het menu door, zoals in het origineel.

use crate::av::AvPlayer;
use crate::bieb;
use crate::gfx::*;
use crate::iptv::{self, Channel};
use crate::text::W;
use crate::ui::*;
use crate::{jotta, opname, store};
use serde_json::json;
use std::rc::Rc;

pub struct Film {
    pub p: AvPlayer,
    pub title: String,
    pub sub: String,
    pub logo: Option<String>,
    key: String,
    live: Option<(Rc<Vec<Channel>>, usize)>,
    size: (u32, u32),
    look: (i32, i32, bool),
    pub shown: bool,
    saved: f64,
}

impl Film {
    /// Nieuwste beeld naar de grafische kaart.
    pub fn pump(&mut self, g: &mut Gfx) -> bool {
        let Some(f) = self.p.frame() else { return false };
        self.size = (f.w, f.h);
        self.look = (f.format, f.matrix, f.full);
        g.set_video(&f);
        self.shown = true;
        true
    }
    pub fn fit(&self, q: R) -> R {
        let i = self.p.info();
        let sar = if i.sar > 0.0 { i.sar as f32 } else { 1.0 };
        let (mut w, mut h) = (self.size.0.max(1) as f32 * sar, self.size.1.max(1) as f32);
        if i.rotation % 180 != 0 {
            std::mem::swap(&mut w, &mut h);
        }
        let k = (q.w / w).min(q.h / h);
        r(q.cx() - w * k / 2.0, q.cy() - h * k / 2.0, w * k, h * k)
    }
    pub fn draw(&self, c: &mut Canvas, q: R, a: f32) {
        if self.shown {
            c.video(q, self.p.info().rotation, self.look.0, self.look.1, self.look.2, al(WHITE, a));
        }
    }
    pub fn channel(&self) -> Option<&Channel> {
        self.live.as_ref().and_then(|l| l.0.get(l.1))
    }
    fn remember(&mut self) {
        if self.live.is_some() || self.key.is_empty() {
            return;
        }
        let (p, d) = (self.p.pos(), self.p.info().duration);
        if d < 240.0 || (p - self.saved).abs() < 8.0 {
            return;
        }
        self.saved = p;
        let mut v = store::get("verder");
        if !v.is_object() {
            v = json!({});
        }
        if p > 30.0 && p < d * 0.96 {
            v[&self.key] = json!(p);
        } else if let Some(o) = v.as_object_mut() {
            o.remove(&self.key);
        }
        store::set("verder", v);
    }
    pub fn tick(&mut self) {
        self.remember();
    }
}
impl Drop for Film {
    fn drop(&mut self) {
        self.saved = -100.0;
        self.remember();
    }
}
pub fn resume(key: &str) -> f64 {
    store::get("verder").get(key).and_then(|v| v.as_f64()).unwrap_or(0.0)
}

/// Iets afspelen; `key` is een bestand, een webadres of `jotta:…`.
pub fn play(x: &mut Ctx, title: &str, sub: &str, key: &str, at: f64) {
    let (url, headers) = match key.strip_prefix("jotta:") {
        Some(p) => match jotta::access() {
            Ok(t) => (jotta::url(p, "?mode=bin"), format!("Authorization: Bearer {t}\r\n")),
            Err(e) => return x.say(format!("Jottacloud: {e}")),
        },
        None => (key.to_string(), String::new()),
    };
    x.speler.stop();
    x.film = None;
    let p = AvPlayer::play(&x.audio, &url, &headers, true, false, at);
    x.film = Some(Film { p, title: title.into(), sub: sub.into(), logo: None, key: key.into(), live: None, size: (16, 9), look: (0, 1, false), shown: false, saved: at });
    if at > 0.0 {
        x.say(format!("Verder bij {}", clock(at)));
    }
    x.push(FilmPage::new());
}
pub fn tune(x: &mut Ctx, list: Rc<Vec<Channel>>, i: usize) {
    let Some(c) = list.get(i).cloned() else { return };
    x.speler.stop();
    x.film = None;
    store::set("laatste_zender", json!(c.id));
    let p = AvPlayer::play(&x.audio, &c.url, "", true, true, 0.0);
    x.film = Some(Film { p, title: c.name.clone(), sub: String::new(), logo: c.logo.clone(), key: c.id.clone(), live: Some((list, i)), size: (16, 9), look: (0, 1, false), shown: false, saved: 0.0 });
}
pub fn watch(x: &mut Ctx, list: Rc<Vec<Channel>>, i: usize) {
    tune(x, list, i);
    x.push(FilmPage::new());
}

/// Live-tv: verder met de laatste zender, of eerst instellen.
pub fn live(x: &mut Ctx) {
    if iptv::profile().is_none() {
        return x.push(crate::forms::tv_setup());
    }
    if x.film.as_ref().is_some_and(|f| f.live.is_some()) {
        return x.push(FilmPage::new());
    }
    let last = store::text("laatste_zender");
    let list = bieb::read(|b| {
        let l = &b.catalog.channels;
        let c = l.iter().find(|c| c.id == last).or(l.first())?;
        let v: Vec<Channel> = l.iter().filter(|o| o.cat == c.cat).cloned().collect();
        let i = v.iter().position(|o| o.id == c.id).unwrap_or(0);
        Some((Rc::new(v), i))
    });
    match list {
        Some((l, i)) => watch(x, l, i),
        None => x.push(crate::pages::channels()),
    }
}

pub fn pick(x: &mut Ctx) {
    let f = rfd::FileDialog::new().set_title("Bestand afspelen").add_filter("Video en muziek", &["mp4", "mkv", "mov", "avi", "m4v", "webm", "wmv", "mpg", "mpeg", "ts", "vob", "mp3", "m4a", "flac", "wav", "ogg"]).pick_file();
    if let Some(f) = f {
        open(x, &f.to_string_lossy());
    }
}
pub fn open(x: &mut Ctx, path: &str) {
    let name = std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    if bieb::kind(path) == 'a' {
        x.film = None;
        x.speler.play(vec![std::sync::Arc::new(bieb::Track { id: path.into(), title: name, art: Some(format!("art:{path}")), ..Default::default() })], 0);
        x.push(crate::now::Now::new());
    } else {
        play(x, &name, "", path, resume(path));
    }
}

pub struct FilmPage {
    show: f32,
    bar: An,
    dead: bool,
}
impl FilmPage {
    pub fn new() -> FilmPage {
        FilmPage { show: -1.0, bar: An::default(), dead: false }
    }
}

/// Programma van nu op een zender.
fn current(ch: &Channel) -> Option<(iptv::Program, Option<iptv::Program>)> {
    bieb::read(|b| {
        let p = b.epg.at(&ch.epg, now())?.clone();
        let n = b.epg.at(&ch.epg, p.stop).cloned();
        Some((p, n))
    })
}

impl Page for FilmPage {
    fn draw(&mut self, c: &mut Canvas, x: &mut Ctx, age: f32) {
        if self.show < 0.0 {
            self.show = x.time;
        }
        let Some(f) = &x.film else {
            if !std::mem::replace(&mut self.dead, true) {
                x.back();
            }
            return;
        };
        let full = r(0.0, 0.0, c.w, 720.0);
        c.rect(full, 0.0, hex(0x000000));
        f.draw(c, f.fit(full), ease(age, 0.0, 0.3));
        let (title, sub, logo_key, ch) = (f.title.clone(), f.sub.clone(), f.logo.clone(), f.channel().cloned());
        let (buffering, err, paused, rec) = (f.p.buffering() || !f.shown, f.p.error(), f.p.paused(), f.p.recording());
        let (pos, dur) = (f.p.pos(), f.p.info().duration);
        if let Some(s) = f.p.subtitle() {
            for (i, l) in s.lines().rev().enumerate() {
                let y = 640.0 - i as f32 * 40.0 - self.bar.v * 110.0;
                for (dx, dy) in [(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0), (2.0, 2.0)] {
                    c.text(l, c.w / 2.0 + dx, y + dy, 32.0, W::Semibold, al(hex(0x000000), 0.8), Align::C);
                }
                c.text(l, c.w / 2.0, y, 32.0, W::Semibold, WHITE, Align::C);
            }
        }
        let note = f.p.note();
        let ended = f.p.ended() && f.live.is_none();
        if let Some(n) = note {
            x.say(n);
        }
        if let Some(e) = err {
            c.background(1.0);
            c.para(&format!("“{title}” kan niet worden afgespeeld.\n{e}"), 211.0, 252.0, 760.0, 28.0, 36.0, W::Semilight, WHITE, 6);
        } else if buffering && age > 0.25 {
            spinner(c, x, c.w / 2.0, 360.0, 1.2);
        }
        if ended && !self.dead {
            self.dead = true;
            x.film = None;
            x.back();
            return;
        }

        // Informatiebalk onderin.
        let want = x.time - self.show < 3.5 || paused || x.time - x.mouse_seen < 2.5 || buffering;
        self.bar.to = if want { 1.0 } else { 0.0 };
        let b = self.bar.step(x, 9.0);
        if b < 0.01 {
            return;
        }
        c.push();
        c.alpha(b);
        c.shift(0.0, (1.0 - b) * 40.0);
        let q = r(0.0, 520.0, c.w, 200.0);
        c.grad_v(r(0.0, 470.0, c.w, 50.0), 0.0, al(hex(0x0A2A55), 0.0), al(hex(0x0E3767), 0.72));
        c.grad4(q, 0.0, [al(hex(0x1F5C93), 0.80), al(hex(0x0E3767), 0.72), al(hex(0x061E45), 0.94), al(hex(0x04163A), 0.92)]);
        c.rect(r(0.0, 519.0, c.w, 1.2), 0.0, al(hex(0x9CCBEA), 0.35));
        let mut tx = 76.0;
        if let Some(l) = &logo_key {
            if logo(c, x, l, r(60.0, 542.0, 110.0, 84.0)) {
                tx = 196.0;
            }
        }
        let max = c.w - tx - 90.0;
        if let Some(ch) = &ch {
            let p = current(ch);
            c.text_fit(&title, tx, 550.0, max, 30.0, W::Semilight, WHITE);
            if let Some((p, n)) = p {
                c.text_fit(&format!("{} – {}   {}", hm(p.start), hm(p.stop), p.title), tx, 588.0, max, 24.0, W::Semibold, WHITE);
                let t = n.map(|n| format!("Straks {}   {}", hm(n.start), n.title)).unwrap_or(p.desc.clone());
                c.text_fit(&t, tx, 620.0, max, 20.0, W::Regular, PALE);
                progress(c, tx, 652.0, max * 0.6, (now() - p.start) as f32 / (p.stop - p.start).max(1) as f32);
            } else {
                c.text("Live", tx, 588.0, 22.0, W::Regular, PALE, Align::L);
            }
        } else {
            c.text_fit(&title, tx, 552.0, max, 32.0, W::Semilight, WHITE);
            c.text_fit(&sub, tx, 588.0, max, 21.0, W::Regular, PALE);
            let bw = c.w - 152.0;
            c.text(&clock(pos), 76.0, 622.0, 21.0, W::Semibold, WHITE, Align::L);
            c.text(&if dur > 0.0 { clock(dur) } else { String::new() }, 76.0 + bw, 622.0, 21.0, W::Regular, PALE, Align::R);
            if dur > 0.0 {
                progress(c, 76.0, 650.0, bw, (pos / dur) as f32);
                x.hot(c, r(70.0, 636.0, bw + 12.0, 28.0), Hit(41, 0));
            }
        }
        if paused {
            c.icon("pause", c.w - 90.0, 552.0, 30.0, WHITE);
        }
        if rec {
            c.icon("rec", c.w - 130.0, 552.0, 26.0, hex(0xE5392E));
        }
        c.pop();
    }
    fn key(&mut self, k: Key, x: &mut Ctx) -> bool {
        self.show = x.time;
        let Some(f) = &mut x.film else { return false };
        let live = f.live.clone();
        match k {
            Key::Enter if live.is_none() => {
                let p = !f.p.paused();
                f.p.pause(p)
            }
            Key::Enter | Key::Info => {}
            Key::Left if live.is_none() => f.p.seek(f.p.pos() - 10.0),
            Key::Right if live.is_none() => f.p.seek(f.p.pos() + 30.0),
            Key::Up | Key::Down | Key::PageUp | Key::PageDown => {
                if let Some((l, i)) = live {
                    let n = l.len();
                    let to = if matches!(k, Key::Up | Key::PageUp) { (i + 1) % n } else { (i + n - 1) % n };
                    tune(x, l, to);
                } else {
                    x.audio.set_volume(x.audio.volume() + if k == Key::Up { 0.05 } else { -0.05 });
                }
            }
            Key::Char('a') => f.p.next_audio(),
            Key::Char('s') => f.p.next_sub(),
            Key::Char('r') => record(x),
            Key::Char('g') => crate::guide::open(x),
            _ => return false,
        }
        true
    }
    fn click(&mut self, h: Hit, x: &mut Ctx) {
        self.show = x.time;
        if h == Hit(41, 0) {
            if let Some(f) = &x.film {
                // Breedte van het veld volgt uit de aanwijsbare rechthoek.
                if let Some((q, _)) = x.hots.iter().find(|h| h.1 == Hit(41, 0)) {
                    let k = ((x.mouse.0 - q.x - 6.0) / (q.w - 12.0)).clamp(0.0, 1.0) as f64;
                    f.p.seek(k * f.p.info().duration);
                }
            }
        }
    }
    fn wheel(&mut self, d: i32, x: &mut Ctx) {
        x.audio.set_volume(x.audio.volume() + d as f32 * 0.03);
    }
    fn bare(&self) -> bool {
        true
    }
    fn is_film(&self) -> bool {
        true
    }
}

pub fn progress(c: &mut Canvas, x: f32, y: f32, w: f32, k: f32) {
    let k = k.clamp(0.0, 1.0);
    c.rect(r(x, y - 4.0, w, 8.0), 4.0, al(hex(0x02102C), 0.75));
    c.stroke(r(x, y - 4.0, w, 8.0), 4.0, 1.0, al(hex(0x9CCBEA), 0.3), al(hex(0x9CCBEA), 0.5));
    c.grad_v(r(x, y - 4.0, (w * k).max(8.0), 8.0), 4.0, hex(0xA9E2FF), hex(0x3C97CC));
}

/// De opnameknop: neemt op wat je kijkt.
pub fn record(x: &mut Ctx) {
    let Some(f) = &x.film else { return x.say("Zet eerst een zender aan om op te nemen") };
    let Some(ch) = f.channel().cloned() else { return x.say("Alleen live-tv kan worden opgenomen") };
    if f.p.recording() {
        f.p.record(None);
        x.say("Opname gestopt; je vindt hem bij tv-opnamen");
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(1));
            bieb::scan_recordings();
        });
    } else {
        let t = current(&ch).map(|p| p.0.title).unwrap_or(ch.name.clone());
        f.p.record(Some((opname::file(&t), t.clone())));
        x.say(format!("“{t}” wordt opgenomen"));
    }
}
