//! Het raamwerk onder alle schermen: invoer, aanwijzen, animaties en vaste onderdelen
//! (koppen, knoppen, sterren) in de stijl van het origineel.

use crate::audio::{Audio, Blip};
use crate::film::Film;
use crate::gfx::*;
use crate::images::Images;
use crate::speler::Speler;
use crate::store;
use crate::text::W;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Back,
    Home,
    PageUp,
    PageDown,
    Char(char),
    Erase,
    Play,
    Stop,
    Next,
    Prev,
    Info,
    Tab,
}

/// Iets aanwijsbaars op het scherm: soort en volgnummer.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hit(pub u16, pub usize);
/// Vanaf hier zijn de soorten van het venster zelf (terug, volume, …).
pub const CHROME: u16 = 900;

pub type Do = Rc<dyn Fn(&mut Ctx)>;
pub fn act(f: impl Fn(&mut Ctx) + 'static) -> Do {
    Rc::new(f)
}

pub enum Cmd {
    Push(Box<dyn Page>),
    /// Dit scherm vervangen door een ander.
    Swap(Box<dyn Page>),
    Back,
    Home,
    Quit,
    Minimize,
    Fullscreen,
}

pub trait Page {
    fn draw(&mut self, c: &mut Canvas, x: &mut Ctx, age: f32);
    fn key(&mut self, k: Key, x: &mut Ctx) -> bool;
    fn hover(&mut self, _h: Hit, _x: &mut Ctx) {}
    fn click(&mut self, h: Hit, x: &mut Ctx) {
        self.hover(h, x);
        self.key(Key::Enter, x);
    }
    fn wheel(&mut self, d: i32, x: &mut Ctx) {
        self.key(if d < 0 { Key::Down } else { Key::Up }, x);
    }
    /// Ligt over het vorige scherm heen (venstertje, detailpaneel).
    fn overlay(&self) -> bool {
        false
    }
    /// Vult het hele scherm zelf (film, diavoorstelling).
    fn bare(&self) -> bool {
        false
    }
    /// Hoe de hoezenwand meedoet: 0 = niet, 1 = bovenin (menu Start), 2 = helemaal (Nu afspelen).
    fn wall(&self) -> u8 {
        0
    }
    fn is_film(&self) -> bool {
        false
    }
    /// Toont dit scherm linksonder wat er speelt?
    fn inset(&self) -> bool {
        false
    }
    fn typing(&self) -> bool {
        false
    }
    /// Een vraag die eerst een antwoord wil: de knoppen linksboven worden grijs.
    fn asks(&self) -> bool {
        false
    }
}

pub struct Ctx {
    pub img: Images,
    pub audio: Arc<Audio>,
    pub speler: Speler,
    pub film: Option<Film>,
    pub time: f32,
    pub dt: f32,
    pub mouse: (f32, f32),
    pub mouse_seen: f32,
    pub live: bool,
    pub hots: Vec<(R, Hit)>,
    pub todo: Vec<Cmd>,
    pub toast: Option<(String, f32)>,
    /// Er beweegt iets: op volle snelheid blijven tekenen.
    pub moving: bool,
    pub fullscreen: bool,
}

impl Ctx {
    pub fn push(&mut self, p: impl Page + 'static) {
        self.todo.push(Cmd::Push(Box::new(p)));
    }
    pub fn back(&mut self) {
        self.todo.push(Cmd::Back);
    }
    pub fn say(&mut self, s: impl Into<String>) {
        self.toast = Some((s.into(), self.time));
    }
    pub fn hot(&mut self, c: &Canvas, q: R, h: Hit) {
        if self.live {
            let q = c.on_screen(q);
            if q.w > 1.0 && q.h > 1.0 {
                self.hots.push((q, h));
            }
        }
    }
    pub fn picture(&mut self, key: &str, big: bool) -> Option<Img> {
        let i = self.img.get(key, big, self.time);
        if i.is_some_and(|i| i.age < 0.4) {
            self.moving = true;
        }
        i
    }
    pub fn tick(&self) {
        if store::flag("geluidjes", true) {
            self.audio.blip(Blip::Move);
        }
    }
    pub fn tock(&self) {
        if store::flag("geluidjes", true) {
            self.audio.blip(Blip::Select);
        }
    }
}
pub use crate::images::Img;

/// Waarde die vloeiend naar zijn doel glijdt.
#[derive(Clone, Copy, Default)]
pub struct An {
    pub v: f32,
    pub to: f32,
}
impl An {
    pub fn at(v: f32) -> An {
        An { v, to: v }
    }
    pub fn step(&mut self, x: &mut Ctx, speed: f32) -> f32 {
        self.v += (self.to - self.v) * (1.0 - (-x.dt * speed).exp());
        if (self.to - self.v).abs() < 0.0015 * self.to.abs().max(1.0).min(200.0) {
            self.v = self.to;
        } else {
            x.moving = true;
        }
        self.v
    }
}
/// 0→1 tussen `from` en `from+len`, zacht uitlopend.
pub fn ease(age: f32, from: f32, len: f32) -> f32 {
    let t = ((age - from) / len).clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

// ---- kleuren uit de opname ----
pub const TEAL: Rgba = hex(0x2BA6C0);
pub const PALE: Rgba = hex(0x8FC7EE);
pub const SOFT: Rgba = hex(0xB9DCF5);
pub const DIM: Rgba = hex(0x6E9FC6);

/// Grote lichte schermtitel rechtsboven, die naar onderen vervaagt.
pub fn title(c: &mut Canvas, s: &str, age: f32) {
    let a = ease(age, 0.18, 0.35);
    let x = c.w - 52.0 + (1.0 - a) * 24.0;
    c.push();
    c.alpha(a);
    c.clip(r(0.0, 30.0, c.w, 82.0), [0.0, 0.0, 0.0, 66.0]);
    c.text(s, x, 76.0, 60.0, W::Light, hex(0x2A9DBE), Align::R);
    c.pop();
}
/// Titel links ("instellingen").
pub fn left_title(c: &mut Canvas, s: &str, age: f32) {
    c.push();
    c.alpha(ease(age, 0.05, 0.3));
    c.clip(r(0.0, 30.0, 470.0, 62.0), [0.0, 0.0, 30.0, 50.0]);
    c.text(s, 181.0, 66.0, 37.0, W::Light, al(hex(0x8DB9E0), 0.8), Align::L);
    c.pop();
}

/// Het glanzende kader om wat gekozen is.
pub fn glass(c: &mut Canvas, q: R, a: f32) {
    c.glow(q, 4.0, 10.0, al(hex(0x7CC4F0), 0.16 * a));
    c.rect(q, 4.0, al(hex(0x07254C), 0.55 * a));
    c.grad4(q, 4.0, [al(hex(0xC9D9E8), 0.75 * a), al(hex(0x5E86AE), 0.25 * a), al(hex(0x1A4D7D), 0.15 * a), al(hex(0x1A5688), 0.30 * a)]);
    c.push();
    c.clip(r(q.x, q.y + q.h * 0.5, q.w, q.h * 0.5), [0.0; 4]);
    c.grad4(q, 4.0, [al(hex(0x0A2E5A), 0.75 * a), al(hex(0x0A2E5A), 0.35 * a), al(hex(0x0F3B69), 0.55 * a), al(hex(0x1C5C8E), 0.45 * a)]);
    c.pop();
    c.stroke(q, 4.0, 1.8, al(hex(0xDCEBF5), 0.95 * a), al(hex(0x8CB1CC), 0.8 * a));
}
/// Knop zonder keuze: vaag kader.
pub fn button(c: &mut Canvas, x: &mut Ctx, q: R, label: &str, icon: &'static str, on: bool, h: Hit, size: f32, align: Align) {
    if on {
        glass(c, q, 1.0);
    } else {
        c.stroke(q, 4.0, 1.2, al(WHITE, 0.16), al(WHITE, 0.10));
    }
    let col = if on { WHITE } else { al(WHITE, 0.62) };
    let mut tx = if align == Align::C { q.cx() } else { q.x + 8.0 };
    if !icon.is_empty() {
        c.icon(icon, q.x + 20.0, q.cy(), 18.0, col);
        tx += if align == Align::C { 10.0 } else { 26.0 };
    }
    c.text(label, tx, q.cy(), size, W::Semibold, col, align);
    x.hot(c, q, h);
}

/// Actielinkje boven de tabbladen: "▸ alles afspelen".
pub fn link(c: &mut Canvas, x: &mut Ctx, icon: &'static str, label: &str, px: f32, y: f32, on: bool, base: Rgba, h: Hit) {
    if on {
        let b = r(px - 36.0, y - 13.0, 28.0, 25.0);
        c.glow(b, 3.0, 9.0, al(hex(0x9FDCFF), 0.5));
        c.grad_v(b, 3.0, hex(0x5F87AA), hex(0x0D2F55));
        c.stroke(b, 3.0, 1.2, hex(0xD6E8F3), hex(0x86A9C2));
    }
    c.icon(icon, px - 22.0, y, 15.0, WHITE);
    let w = c.text(label, px, y, 22.5, W::Regular, if on { WHITE } else { base }, Align::L);
    x.hot(c, r(px - 40.0, y - 16.0, w + 50.0, 32.0), h);
}

pub fn stars(c: &mut Canvas, x: &mut Ctx, px: f32, y: f32, size: f32, n: u8, kind: u16) {
    for i in 0..5 {
        let cx = px + size / 2.0 + i as f32 * size * 1.3;
        c.icon("star", cx, y, size, if (i as u8) < n { hex(0xF3D96B) } else { al(hex(0x7FA7CB), 0.55) });
        x.hot(c, r(cx - size * 0.65, y - size * 0.7, size * 1.3, size * 1.4), Hit(kind, i));
    }
}

/// Draaiend ringetje bij het wachten.
pub fn spinner(c: &mut Canvas, x: &mut Ctx, cx: f32, cy: f32, s: f32) {
    x.moving = true;
    let q = |d: f32| r(cx - d, cy - d, 2.0 * d, 2.0 * d);
    c.glow(q(24.0 * s), 24.0 * s, 16.0 * s, al(hex(0x6FD0FF), 0.55));
    c.grad_v(q(27.0 * s), 27.0 * s, al(hex(0xE4F6FF), 0.85), al(hex(0x7CB4D2), 0.85));
    c.grad_v(q(21.0 * s), 21.0 * s, hex(0x0B2C52), hex(0x14507C));
    for i in 0..10 {
        let a = i as f32 / 10.0 * std::f32::consts::TAU;
        let k = ((x.time * 1.1 - i as f32 / 10.0).rem_euclid(1.0) * 1.6 - 0.6).max(0.08);
        let (px, py) = (cx + a.sin() * 15.5 * s, cy - a.cos() * 15.5 * s);
        c.rect(r(px - 3.0 * s, py - 3.0 * s, 6.0 * s, 6.0 * s), 3.0 * s, al(hex(0x9BE6FF), k));
    }
    c.grad_v(q(9.0 * s), 9.0 * s, hex(0xBDEBFF), hex(0x2F7FAE));
}

/// Een plaatje dat invloeit; tot die tijd het blauwgroene vlak uit het origineel.
pub fn tile(c: &mut Canvas, x: &mut Ctx, key: Option<&str>, big: bool, q: R, icon: &'static str, gray: f32) {
    let i = key.and_then(|k| x.picture(k, big));
    let k = i.map(|i| (i.age / 0.35).clamp(0.0, 1.0)).unwrap_or(0.0);
    if k < 1.0 {
        c.grad4(q, 0.0, [hex(0x3E8FA8), hex(0x2C7594), hex(0x2A6E90), hex(0x1D5A7E)]);
        if !icon.is_empty() && (key.is_none() || key.is_some_and(|k| x.img.failed(k, big))) {
            c.icon(icon, q.cx(), q.cy(), q.h.min(q.w) * 0.45, al(WHITE, 0.35));
        }
    }
    if let Some(i) = i {
        c.cover(i.id, i.size, q, 0.0, al(WHITE, k), gray);
    }
}
/// Een logo dat er helemaal op past.
pub fn logo(c: &mut Canvas, x: &mut Ctx, key: &str, q: R) -> bool {
    let Some(i) = x.picture(key, false) else { return false };
    let k = (q.w / i.size.0 as f32).min(q.h / i.size.1.max(1) as f32);
    let (w, h) = (i.size.0 as f32 * k, i.size.1 as f32 * k);
    c.image(i.id, r(q.cx() - w / 2.0, q.cy() - h / 2.0, w, h), 0.0, al(WHITE, (i.age / 0.3).min(1.0)));
    true
}

pub fn clock(s: f64) -> String {
    let s = s.max(0.0) as i64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}
pub fn hm(t: i64) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_opt(t, 0).single().map(|d| d.format("%H:%M").to_string()).unwrap_or_default()
}
pub fn date(t: i64) -> String {
    use chrono::TimeZone;
    if t <= 0 {
        return String::new();
    }
    chrono::Local.timestamp_opt(t, 0).single().map(|d| d.format("%-d-%-m-%Y").to_string()).unwrap_or_default()
}
pub const DAYS: [&str; 7] = ["maandag", "dinsdag", "woensdag", "donderdag", "vrijdag", "zaterdag", "zondag"];
pub const MONTHS: [&str; 12] = ["januari", "februari", "maart", "april", "mei", "juni", "juli", "augustus", "september", "oktober", "november", "december"];
pub fn month(t: i64) -> String {
    use chrono::{Datelike, TimeZone};
    chrono::Local.timestamp_opt(t, 0).single().map(|d| format!("{} {}", MONTHS[d.month0() as usize], d.year())).unwrap_or_default()
}
pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}
pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}
