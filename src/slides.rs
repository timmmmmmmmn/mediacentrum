//! Foto's op volledig scherm: diavoorstelling met rustige beweging, en de fotowand.

use crate::bieb::{self, Foto};
use crate::gfx::*;
use crate::now::music_band;
use crate::store;
use crate::text::W;
use crate::ui::*;

pub struct Slides {
    list: Vec<Foto>,
    at: usize,
    prev: Option<usize>,
    since: f32,
    pub playing: bool,
    dir: f32,
    info: f32,
}
pub fn show(x: &mut Ctx, list: Vec<Foto>, at: usize, playing: bool) {
    let key = list.get(at).map(|f| f.key.clone());
    let list: Vec<Foto> = list.into_iter().filter(|f| !f.video).collect();
    if list.is_empty() {
        return x.say("Hier staan geen foto's in");
    }
    let at = key.and_then(|k| list.iter().position(|f| f.key == k)).unwrap_or(0);
    x.push(Slides { list, at, prev: None, since: -1.0, playing, dir: 1.0, info: -9.0 });
}
impl Slides {
    fn go(&mut self, d: i64, x: &Ctx) {
        self.prev = Some(self.at);
        self.at = (self.at as i64 + d).rem_euclid(self.list.len() as i64) as usize;
        self.since = -1.0;
        self.dir = d as f32;
        let _ = x;
    }
    fn draw_one(&self, c: &mut Canvas, x: &mut Ctx, i: usize, t: f32, a: f32) -> bool {
        let f = &self.list[i];
        // Eerst de kleine versie, dan scherp eroverheen.
        let small = x.picture(&f.key, false);
        let big = x.picture(&f.key, true);
        let Some(p) = big.or(small) else { return x.img.failed(&f.key, true) };
        let (w, h) = (p.size.0 as f32, p.size.1.max(1) as f32);
        let fill = self.playing && w / h > 1.2;
        let k = if fill { (c.w / w).max(720.0 / h) } else { (c.w / w).min(720.0 / h) };
        // Rustig in- of uitzoomen en schuiven.
        let (z, dx, dy) = if self.playing {
            let s = t / 14.0;
            let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
            (1.05 + 0.10 * if i % 3 == 0 { 1.0 - s } else { s }, sign * (s - 0.35) * 46.0, ((i % 5) as f32 - 2.0) * (s - 0.35) * 10.0)
        } else {
            (1.0, 0.0, 0.0)
        };
        let (w, h) = (w * k * z, h * k * z);
        c.image(p.id, r(c.w / 2.0 - w / 2.0 + dx, 360.0 - h / 2.0 + dy, w, h), 0.0, al(WHITE, a));
        big.is_some()
    }
}
impl Page for Slides {
    fn draw(&mut self, c: &mut Canvas, x: &mut Ctx, age: f32) {
        if self.since < 0.0 {
            self.since = x.time;
        }
        if self.playing {
            x.moving = true;
        }
        let t = x.time - self.since;
        c.rect(r(0.0, 0.0, c.w, 720.0), 0.0, al(hex(0x000000), ease(age, 0.0, 0.3)));
        let fade = if self.playing { 1.3 } else { 0.28 };
        let k = (t / fade).min(1.0);
        if k < 1.0 {
            x.moving = true;
            if let Some(p) = self.prev {
                self.draw_one(c, x, p, 7.0 + t, 1.0);
                if !self.playing {
                    c.rect(r(0.0, 0.0, c.w, 720.0), 0.0, al(hex(0x000000), k));
                }
            }
        }
        let ready = self.draw_one(c, x, self.at, t, k * k * (3.0 - 2.0 * k));
        if !ready && x.picture(&self.list[self.at].key.clone(), false).is_none() {
            spinner(c, x, c.w / 2.0, 360.0, 1.0);
        }
        // De volgende vast klaarzetten.
        let next = self.list[(self.at + 1) % self.list.len()].key.clone();
        x.picture(&next, true);
        let secs = store::num("dia_seconden", 7.0) as f32;
        if self.playing && t > secs && ready {
            self.go(1, x);
        }
        if x.speler.active() && self.playing && t.min(age) < 5.0 && (self.at % 4 == 0 || age < 5.0) {
            c.push();
            c.alpha((t / 0.6).min(1.0).min(5.0 - t.min(age)).clamp(0.0, 1.0));
            music_band(c, x);
            c.pop();
        }
        let a = (3.0 - (x.time - self.info)).clamp(0.0, 1.0).max(if x.time - x.mouse_seen < 2.5 { 1.0 } else { 0.0 });
        if a > 0.0 {
            c.push();
            c.alpha(a);
            c.grad_v(r(0.0, 560.0, c.w, 160.0), 0.0, al(hex(0x061E45), 0.0), al(hex(0x061E45), 0.88));
            let f = &self.list[self.at];
            c.text_fit(&f.name.clone(), 60.0, 640.0, 560.0, 27.0, W::Semibold, WHITE);
            c.text(&format!("{}   {} van {}", date(f.date), self.at + 1, self.list.len()), 60.0, 674.0, 20.0, W::Regular, PALE, Align::L);
            c.pop();
        }
    }
    fn key(&mut self, k: Key, x: &mut Ctx) -> bool {
        match k {
            Key::Right | Key::Down | Key::Next | Key::PageDown => self.go(1, x),
            Key::Left | Key::Up | Key::Prev | Key::PageUp => self.go(-1, x),
            Key::Enter => {
                self.playing = !self.playing;
                self.since = x.time;
                self.prev = None;
                x.say(if self.playing { "Diavoorstelling loopt" } else { "Diavoorstelling gepauzeerd" });
            }
            Key::Info => self.info = x.time,
            Key::Char(c @ '1'..='5') => {
                let key = self.list[self.at].key.clone();
                bieb::set_stars(&key, c as u8 - b'0');
                let n = bieb::stars(&key);
                x.say(if n == 0 { "Waardering gewist".into() } else { "★".repeat(n as usize) });
            }
            _ => return false,
        }
        true
    }
    fn click(&mut self, _: Hit, x: &mut Ctx) {
        self.key(Key::Right, x);
    }
    fn bare(&self) -> bool {
        true
    }
}

pub fn everything() -> Vec<Foto> {
    bieb::read(|b| b.folders.iter().chain(&b.cloud).flat_map(|f| f.items.iter().filter(|i| !i.video).cloned()).collect())
}

/// Zwart-witte foto's drijven voorbij; af en toe komt er één in kleur naar voren.
struct Muur {
    list: Vec<Foto>,
    star: usize,
    since: f32,
}
pub fn wall(x: &mut Ctx) {
    let mut l = everything();
    if l.is_empty() {
        return x.say("Er staan nog geen foto's in je bibliotheek");
    }
    let o = crate::speler::mix_up(l.len());
    l = o.into_iter().take(90).map(|i| l[i].clone()).collect();
    x.push(Muur { list: l, star: 0, since: -1.0 });
}
impl Page for Muur {
    fn draw(&mut self, c: &mut Canvas, x: &mut Ctx, age: f32) {
        x.moving = true;
        if self.since < 0.0 {
            self.since = x.time;
        }
        c.rect(r(0.0, 0.0, c.w, 720.0), 0.0, al(hex(0x0E0E0E), ease(age, 0.0, 0.4)));
        let n = self.list.len();
        for row in 0..6 {
            let speed = [9.0, -7.0, 12.0, -10.0, 8.0, -12.0][row];
            let span = 13.0 * 172.0;
            for i in 0..13 {
                let seed = row * 31 + i * 17;
                if seed % 5 == 0 {
                    continue;
                }
                let px = (i as f32 * 172.0 + x.time * speed + row as f32 * 61.0).rem_euclid(span) - 180.0;
                if px > c.w {
                    continue;
                }
                let k = ease(age, 0.2 + (seed % 23) as f32 * 0.09, 0.6);
                let f = self.list[(row * 13 + i) % n].key.clone();
                let q = r(px, -108.0 + row as f32 * 137.0, 158.0, 122.0);
                let deep = [0.95, 0.35, 0.7, 0.18, 0.5][seed % 5];
                c.push();
                c.alpha(k);
                c.rect(q, 0.0, al(hex(0xE4E4E4), deep));
                if let Some(p) = x.picture(&f, false) {
                    c.cover(p.id, p.size, q.grow(-5.0), 0.0, al(WHITE, deep), 1.0);
                }
                c.pop();
            }
        }
        let t = x.time - self.since;
        if t > 9.0 {
            self.star = (self.star + 1) % n;
            self.since = x.time;
        }
        let f = self.list[self.star].key.clone();
        if let Some(p) = x.picture(&f, true).filter(|_| t > 1.5) {
            let e = ease(t, 1.5, 1.2) * (1.0 - ease(t, 7.8, 1.0));
            let k = (820.0 / p.size.0 as f32).min(560.0 / p.size.1.max(1) as f32) * (0.25 + 0.75 * e + t * 0.004);
            let q = r(c.w * 0.56 - p.size.0 as f32 * k / 2.0, 345.0 - p.size.1 as f32 * k / 2.0, p.size.0 as f32 * k, p.size.1 as f32 * k);
            c.push();
            c.alpha(e);
            c.glow(q.grow(8.0), 0.0, 40.0, al(hex(0x000000), 0.8));
            c.rect(q.grow(8.0), 0.0, hex(0xF4F4F4));
            c.image(p.id, q, 0.0, WHITE);
            c.pop();
        }
        c.push();
        c.alpha(ease(age, 0.6, 0.5));
        music_band(c, x);
        c.pop();
    }
    fn key(&mut self, k: Key, _: &mut Ctx) -> bool {
        matches!(k, Key::Left | Key::Right | Key::Up | Key::Down).then(|| {
            self.star = (self.star + 1) % self.list.len();
            self.since = -1.0
        }).is_some()
    }
    fn click(&mut self, _: Hit, _: &mut Ctx) {}
    fn bare(&self) -> bool {
        true
    }
}
