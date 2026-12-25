//! Nu afspelen, de hoezenwand en de visualisaties.

use crate::bieb::{self};
use crate::film::progress;
use crate::gfx::*;
use crate::panel::{Panel, line};
use crate::store;
use crate::text::W;
use crate::ui::*;

struct Cell {
    /// Kleur (0..6) of een hoes.
    now: Result<usize, String>,
    was: Option<Result<usize, String>>,
    born: f32,
}
/// De wand van hoezen en gekleurde vlakken achter Nu afspelen en het menu.
pub struct Wall {
    cells: Vec<Cell>,
    cols: usize,
    on: An,
    mode: An,
    rng: u32,
    next: f32,
}
const PAPER: [u32; 6] = [0xD9C022, 0xDE3B34, 0x35A889, 0x8873B5, 0x2D86BC, 0xBDB3A2];
const P: f32 = 116.4;

impl Wall {
    pub fn new() -> Wall {
        Wall { cells: vec![], cols: 0, on: An::default(), mode: An::default(), rng: 0x9E3779B9, next: 0.0 }
    }
    fn rnd(&mut self, n: usize) -> usize {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as usize % n.max(1)
    }
    fn pick(&mut self, arts: &[String]) -> Result<usize, String> {
        // Met veel verschillende hoezen bijna alleen hoezen, met weinig ook gekleurde vlakken.
        let share = (30 + arts.len() * 3).min(88);
        if arts.is_empty() || self.rnd(100) >= share { Ok(self.rnd(6)) } else { Err(arts[self.rnd(arts.len())].clone()) }
    }
    pub fn draw(&mut self, c: &mut Canvas, x: &mut Ctx, mode: u8) {
        let want = mode > 0 && x.speler.active();
        self.on.to = if want { 1.0 } else { 0.0 };
        self.on.step(x, if want { 5.0 } else { 9.0 });
        if mode > 0 {
            self.mode.to = (mode - 1) as f32;
        }
        let m = self.mode.step(x, 7.0);
        let on = self.on.v;
        if on < 0.01 {
            self.cells.clear();
            return;
        }
        let cols = (c.w / P).ceil() as usize + 1;
        let arts = arts(x);
        if self.cells.len() != cols * 8 || self.cols != cols {
            self.cols = cols;
            self.cells.clear();
            for _ in 0..cols * 8 {
                let now = self.pick(&arts);
                let born = x.time + 0.4 + self.rnd(280) as f32 / 100.0;
                self.cells.push(Cell { now, was: None, born });
            }
            self.next = x.time + 6.0;
        }
        if x.time > self.next {
            let i = self.rnd(self.cells.len());
            let new = self.pick(&arts);
            let old = std::mem::replace(&mut self.cells[i].now, new);
            self.cells[i].was = Some(old);
            self.cells[i].born = x.time;
            self.next = x.time + 1.1;
        }
        c.push();
        c.alpha(on);
        for i in 0..self.cells.len() {
            let q = r(23.0 - P + (i % cols) as f32 * P, 17.0 - P + (i / cols) as f32 * P, P, P);
            if m < 0.01 && q.y > 470.0 {
                continue;
            }
            let k = ((x.time - self.cells[i].born) / 0.6).clamp(0.0, 1.0);
            if k < 1.0 {
                x.moving = true;
            }
            if let Some(w) = self.cells[i].was.clone() {
                paper(c, x, q, &w, 1.0);
                if k >= 1.0 {
                    self.cells[i].was = None;
                }
            }
            let n = self.cells[i].now.clone();
            paper(c, x, q, &n, k);
        }
        // Naar onderen wegzakken in het blauw (menu) of juist donkere plekken achter de tekst (Nu afspelen).
        let b = hex(0x113E78);
        if m < 1.0 {
            let a = 1.0 - m;
            c.grad_v(r(0.0, 0.0, c.w, 200.0), 0.0, al(b, 0.0), al(b, 0.62 * a));
            c.grad_v(r(0.0, 200.0, c.w, 270.0), 0.0, al(b, 0.62 * a), al(b, 0.97 * a));
            c.grad_v(r(0.0, 470.0, c.w, 250.0), 0.0, al(b, 0.97 * a), al(hex(0x0B2C66), 0.97 * a));
        }
        if m > 0.0 {
            c.glow(r(-60.0, 180.0, 270.0, 330.0), 10.0, 120.0, al(b, 0.78 * m));
            c.glow(r(640.0, 200.0, c.w - 700.0, 300.0), 10.0, 130.0, al(b, 0.93 * m));
        }
        c.pop();
    }
}
fn paper(c: &mut Canvas, x: &mut Ctx, q: R, w: &Result<usize, String>, a: f32) {
    if a <= 0.0 {
        return;
    }
    c.push();
    c.alpha(a);
    let q2 = r(q.x, q.y, q.w - 0.6, q.h - 0.6);
    match w {
        Ok(i) => {
            let k = hex(PAPER[*i % 6]);
            c.grad4(q2, 0.0, [mix(k, hex(0x000000), 0.14), mix(k, WHITE, 0.08), k, mix(k, hex(0x000000), 0.05)]);
        }
        Err(k) => tile(c, x, Some(k), false, q2, "", 0.0),
    }
    // Schaduwrand links en boven, alsof de vlakken over elkaar liggen.
    c.grad4(r(q.x, q.y, 9.0, q2.h), 0.0, [al(hex(0x000000), 0.22), al(hex(0x000000), 0.0), al(hex(0x000000), 0.22), al(hex(0x000000), 0.0)]);
    c.grad_v(r(q.x, q.y, q2.w, 7.0), 0.0, al(hex(0x000000), 0.16), al(hex(0x000000), 0.0));
    c.pop();
}
fn arts(x: &Ctx) -> Vec<String> {
    thread_local!(static C: std::cell::RefCell<(u64, usize, Vec<String>)> = Default::default());
    C.with(|c| {
        let mut c = c.borrow_mut();
        let key = (bieb::rev(), x.speler.queue.len());
        if (c.0, c.1) != key {
            let mut s = std::collections::BTreeSet::new();
            let mut l: Vec<String> = x.speler.queue.iter().take(200).filter_map(|t| t.art.clone().filter(|_| s.insert(t.album.clone()))).collect();
            bieb::read(|b| {
                for t in b.local.iter().chain(&b.spotify) {
                    if l.len() >= 60 {
                        break;
                    }
                    if let Some(a) = t.art.clone().filter(|_| s.insert(t.album.clone())) {
                        l.push(a);
                    }
                }
            });
            *c = (key.0, key.1, l);
        }
        c.2.clone()
    })
}

pub struct Now {
    sel: usize,
    since: f32,
    last: String,
    track_since: f32,
}
const MENU: [&str; 6] = ["Lijst met nummers weergeven", "Visualiseren", "Afbeeldingen weergeven", "Willekeurige volgorde", "Herhalen", "Muziek kopen"];
impl Now {
    pub fn new() -> Now {
        Now { sel: 0, since: 0.0, last: String::new(), track_since: 0.0 }
    }
}
impl Page for Now {
    fn draw(&mut self, c: &mut Canvas, x: &mut Ctx, age: f32) {
        if age < 0.8 {
            x.moving = true;
        }
        if self.since == 0.0 {
            self.since = x.time;
        }
        let Some(t) = x.speler.current().cloned() else {
            c.push();
            c.alpha(ease(age, 0.1, 0.3));
            title(c, "nu afspelen", age);
            c.para("Er wordt nu niets afgespeeld.", 211.0, 252.0, 660.0, 28.0, 35.0, W::Semilight, WHITE, 3);
            c.pop();
            return;
        };
        if self.last != t.id {
            self.last = t.id.clone();
            self.track_since = x.time;
        }
        // De hoes groeit vanuit het midden, het menu schuift van links binnen.
        let e = ease(age, 0.08, 0.55);
        let pic = r(340.0, 206.0, 282.0, 286.0);
        c.push();
        c.zoom(0.25 + 0.75 * e, pic.cx(), pic.cy());
        c.alpha((e * 1.6).min(1.0));
        c.push();
        c.shift(5.0, 8.0);
        c.glow(pic, 0.0, 26.0, al(hex(0x000818), 0.65));
        c.pop();
        tile(c, x, t.art.as_deref(), true, pic, "note", 0.0);
        c.pop();

        let m = ease(age, 0.22, 0.4);
        c.push();
        c.shift(-(1.0 - m) * 260.0, 0.0);
        c.alpha(m);
        for (i, l) in MENU.iter().enumerate() {
            let y = 211.0 + i as f32 * 51.4;
            let q = r(40.5, y - 22.5, 233.0, 46.0);
            let on = i == self.sel && x.live;
            if on {
                glass(c, q, 1.0);
                if c.width(l, 25.0, W::Semibold) > 212.0 {
                    x.moving = true;
                }
                c.text_run(l, 56.0, y, 205.0, 25.0, W::Semibold, WHITE, x.time - self.since);
            } else {
                c.text_fit(l, 56.0, y, 208.0, 25.0, W::Semibold, hex(0xA9D9F7));
            }
            let lit = (i == 3 && x.speler.shuffle) || (i == 4 && x.speler.repeat);
            if lit {
                c.icon("check", 290.0, y, 20.0, hex(0x8FF08C));
            }
            x.hot(c, q, Hit(51, i));
        }
        c.pop();

        let k = ease(age, 0.18, 0.4) * ease(x.time - self.track_since, 0.0, 0.4);
        if k < 1.0 {
            x.moving = true;
        }
        c.push();
        c.alpha(k);
        c.shift((1.0 - k) * -40.0, 0.0);
        let max = c.w - 648.0 - 60.0;
        c.text_fit(&t.title, 648.0, 277.0, max, 27.0, W::Semibold, WHITE);
        c.text_fit(&t.artist, 648.0, 315.0, max, 23.0, W::Regular, WHITE);
        c.text_fit(&t.album, 648.0, 352.0, max, 23.0, W::Regular, WHITE);
        c.text(&clock(x.speler.pos()), 648.0, 391.0, 27.0, W::Regular, hex(0xA9DCF9), Align::L);
        let dur = x.speler.dur();
        // De regel onder de tijd wisselt: sterren, duur, volgende nummer.
        let phase = (x.time - self.track_since) % 21.0;
        let a = |from: f32, to: f32| ((phase - from) / 0.5).clamp(0.0, 1.0).min(((to - phase) / 0.5).clamp(0.0, 1.0));
        let next = x.speler.queue.get(x.speler.at + 1).filter(|_| !x.speler.shuffle).map(|t| t.title.clone());
        c.push();
        c.alpha(a(-1.0, 11.0));
        stars(c, x, 648.0, 430.0, 18.0, bieb::stars(&t.id), 52);
        c.pop();
        c.push();
        c.alpha(a(11.0, 16.0));
        if dur > 0.0 {
            c.text(&format!("Duur van nummer  {}", clock(dur)), 648.0, 429.0, 21.5, W::Regular, hex(0x8FC4EA), Align::L);
        }
        c.pop();
        c.push();
        c.alpha(a(16.0, 21.0));
        if let Some(n) = next {
            c.text_fit(&format!("Hierna  {n}"), 648.0, 429.0, max, 21.5, W::Regular, hex(0x8FC4EA));
        }
        c.pop();
        if dur > 0.0 && x.time - x.mouse_seen < 3.0 {
            progress(c, 648.0, 463.0, 330.0, (x.speler.pos() / dur) as f32);
            x.hot(c, r(642.0, 450.0, 342.0, 26.0), Hit(53, 0));
        }
        c.pop();
    }
    fn key(&mut self, k: Key, x: &mut Ctx) -> bool {
        match k {
            Key::Up => self.sel = self.sel.saturating_sub(1),
            Key::Down => self.sel = (self.sel + 1).min(MENU.len() - 1),
            Key::Left => x.speler.seek(x.speler.pos() - 10.0),
            Key::Right => x.speler.seek(x.speler.pos() + 10.0),
            Key::Char(c @ '1'..='5') => {
                if let Some(t) = x.speler.current() {
                    bieb::set_stars(&t.id.clone(), c as u8 - b'0');
                }
            }
            Key::Enter => {
                x.tock();
                match self.sel {
                    0 => queue(x),
                    1 => x.push(Visual { mode: store::num("visualisatie", 0.0) as usize, peak: vec![], show: 0.0 }),
                    2 => crate::slides::wall(x),
                    3 => {
                        let on = !x.speler.shuffle;
                        x.speler.set_shuffle(on);
                    }
                    4 => x.speler.repeat = !x.speler.repeat,
                    _ => {
                        if let Some(t) = x.speler.current().cloned() {
                            crate::pages::buy(x, &t);
                        }
                    }
                }
                return true;
            }
            _ => return false,
        }
        self.since = x.time;
        x.tick();
        true
    }
    fn hover(&mut self, h: Hit, x: &mut Ctx) {
        if h.0 == 51 && self.sel != h.1 {
            self.sel = h.1;
            self.since = x.time;
            x.tick();
        }
    }
    fn click(&mut self, h: Hit, x: &mut Ctx) {
        match h {
            Hit(51, i) => {
                self.sel = i;
                self.key(Key::Enter, x);
            }
            Hit(52, n) => {
                if let Some(t) = x.speler.current() {
                    bieb::set_stars(&t.id.clone(), n as u8 + 1);
                }
            }
            Hit(53, _) => {
                let k = ((x.mouse.0 - 648.0) / 330.0).clamp(0.0, 1.0) as f64;
                x.speler.seek(k * x.speler.dur());
            }
            _ => {}
        }
    }
    fn wall(&self) -> u8 {
        2
    }
}

fn queue(x: &mut Ctx) {
    let mut p = Panel::new("nu afspelen", [&count(x.speler.queue.len(), "nummer", "nummers"), &clock(x.speler.queue.iter().map(|t| t.dur).sum()), ""], x.speler.current().and_then(|t| t.art.clone()), "note").link("shuffle", "willekeurige volgorde", |x| {
        let on = !x.speler.shuffle;
        x.speler.set_shuffle(on);
        x.say(if on { "Willekeurige volgorde staat aan" } else { "Willekeurige volgorde staat uit" });
    });
    let at = x.speler.at;
    p.list = x.speler.queue.iter().enumerate().take(400).map(|(i, t)| line(if i == at { format!("▸ {}", t.title) } else { t.title.clone() }, if t.dur > 0.0 { clock(t.dur) } else { String::new() }, move |x| {
        let q = x.speler.queue.clone();
        x.speler.play(q, i);
        x.back();
    })).collect();
    x.push(p);
}

struct Visual {
    mode: usize,
    peak: Vec<(f32, f32)>,
    show: f32,
}
const NAMES: [&str; 4] = ["Balken", "Golf", "Kring", "Noorderlicht"];
impl Page for Visual {
    fn draw(&mut self, c: &mut Canvas, x: &mut Ctx, age: f32) {
        x.moving = true;
        if self.show == 0.0 {
            self.show = x.time;
        }
        c.rect(r(0.0, 0.0, c.w, 720.0), 0.0, hex(0x02050F));
        c.push();
        c.alpha(ease(age, 0.0, 0.5));
        const N: usize = 48;
        let b = x.audio.bands(N);
        self.peak.resize(N, (0.0, 0.0));
        for (p, v) in self.peak.iter_mut().zip(&b) {
            p.0 += (v - p.0) * (x.dt * if *v > p.0 { 28.0 } else { 9.0 }).min(1.0);
            p.1 = (p.1 - x.dt * 0.35).max(p.0);
        }
        let hue = |k: f32| {
            let h = (k + x.time * 0.03).fract() * 6.0;
            let f = |n: f32| (((h + n) % 6.0 - 3.0).abs() - 1.0).clamp(0.0, 1.0);
            [f(0.0) * 0.8 + 0.2, f(4.0) * 0.8 + 0.2, f(2.0) * 0.8 + 0.2, 1.0]
        };
        let bass: f32 = self.peak[..6].iter().map(|p| p.0).sum::<f32>() / 6.0;
        match self.mode % 4 {
            0 => {
                let w = (c.w - 160.0) / N as f32;
                for (i, p) in self.peak.iter().enumerate() {
                    let k = hue(i as f32 / N as f32 * 0.5 + 0.5);
                    let (px, h) = (80.0 + i as f32 * w, p.0 * 430.0 + 3.0);
                    c.grad_v(r(px, 540.0 - h, w - 4.0, h), 2.0, k, mix(k, hex(0x02050F), 0.65));
                    c.grad_v(r(px, 544.0, w - 4.0, h * 0.35), 2.0, al(k, 0.25), al(k, 0.0));
                    c.rect(r(px, 534.0 - p.1 * 430.0, w - 4.0, 3.0), 0.0, al(WHITE, 0.8));
                }
            }
            1 => {
                let wv = x.audio.wave(220);
                for layer in 0..5 {
                    let k = al(hue(layer as f32 * 0.12), 0.75 - layer as f32 * 0.13);
                    for i in 0..219 {
                        let px = i as f32 / 219.0 * c.w;
                        let y = |i: usize| 360.0 + wv[i] * (330.0 - layer as f32 * 60.0) + (i as f32 * 0.05 + x.time * 1.2 + layer as f32).sin() * 26.0 * layer as f32;
                        let (a, z) = (y(i), y(i + 1));
                        c.rect(r(px, a.min(z) - 1.5, c.w / 219.0 + 1.0, (a - z).abs() + 3.0), 1.5, k);
                    }
                }
            }
            2 => {
                for ring in 0..3 {
                    for i in 0..N * 2 {
                        let v = self.peak[if i < N { i } else { 2 * N - 1 - i }].0;
                        let a = i as f32 / (2 * N) as f32 * std::f32::consts::TAU + x.time * (0.12 + ring as f32 * 0.07);
                        let d = 110.0 + ring as f32 * 55.0 + bass * 60.0 + v * (130.0 + ring as f32 * 40.0);
                        let s = 5.0 + v * 15.0;
                        let k = hue(i as f32 / N as f32 * 0.25 + ring as f32 * 0.2);
                        let q = r(c.w / 2.0 + a.cos() * d - s / 2.0, 360.0 + a.sin() * d - s / 2.0, s, s);
                        c.glow(q, s / 2.0, s * 1.4, al(k, 0.35));
                        c.rect(q, s / 2.0, al(k, 0.9));
                    }
                }
            }
            _ => {
                for i in 0..N {
                    let v = self.peak[i].0;
                    let k = hue(i as f32 / N as f32 * 0.35 + 0.35);
                    let px = (i as f32 + 0.5) / N as f32 * c.w + (x.time * 0.5 + i as f32 * 0.7).sin() * 30.0;
                    let h = 180.0 + v * 420.0;
                    let y = 380.0 + (x.time * 0.4 + i as f32 * 0.33).sin() * 70.0;
                    c.glow(r(px - 6.0, y - h / 2.0, 12.0, h), 6.0, 46.0 + v * 30.0, al(k, 0.10 + v * 0.30));
                }
            }
        }
        let a = ((x.time - self.show) * 4.0).min(1.0).min((4.0 - (x.time - self.show)).clamp(0.0, 1.0));
        if a > 0.0 {
            c.push();
            c.alpha(a);
            c.text(NAMES[self.mode % 4], c.w - 60.0, 70.0, 34.0, W::Light, WHITE, Align::R);
            c.pop();
            music_band(c, x);
        }
        c.pop();
    }
    fn key(&mut self, k: Key, x: &mut Ctx) -> bool {
        match k {
            Key::Right | Key::Enter | Key::Up => self.mode = (self.mode + 1) % 4,
            Key::Left | Key::Down => self.mode = (self.mode + 3) % 4,
            _ => return false,
        }
        self.show = x.time;
        store::set("visualisatie", serde_json::json!(self.mode));
        true
    }
    fn click(&mut self, _: Hit, x: &mut Ctx) {
        self.key(Key::Right, x);
    }
    fn bare(&self) -> bool {
        true
    }
}

/// De band linksonder met wat er speelt, over een diavoorstelling of visualisatie heen.
pub fn music_band(c: &mut Canvas, x: &mut Ctx) {
    let Some(t) = x.speler.current().cloned() else { return };
    c.push();
    c.clip(r(0.0, 440.0, 520.0, 170.0), [0.0, 0.0, 230.0, 0.0]);
    c.grad_v(r(0.0, 452.0, 520.0, 124.0), 0.0, al(hex(0x4B86B8), 0.85), al(hex(0x123E72), 0.85));
    c.pop();
    tile(c, x, t.art.as_deref(), false, r(43.0, 485.0, 79.0, 79.0), "note", 0.0);
    c.text_fit(&t.title, 143.0, 496.0, 330.0, 26.0, W::Semibold, WHITE);
    c.text_fit(&t.album, 143.0, 528.0, 330.0, 21.5, W::Semibold, WHITE);
    c.text_fit(&t.artist, 143.0, 557.0, 330.0, 21.5, W::Regular, hex(0x55CDEB));
}
