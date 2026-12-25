//! De tv-gids: zenders onder elkaar, de tijd loopt naar rechts.

use crate::bieb;
use crate::film;
use crate::gfx::*;
use crate::iptv::{self, Channel, Program};
use crate::opname;
use crate::panel::Panel;
use crate::store;
use crate::text::W;
use crate::ui::*;
use std::rc::Rc;

pub struct Gids {
    cats: Vec<(String, String)>,
    cat: usize,
    list: Rc<Vec<Channel>>,
    row: usize,
    at: i64,
    top: An,
    left: An,
    base: i64,
    head: bool,
    rev: u64,
    since: f32,
}
const ROWS: usize = 7;
const RH: f32 = 52.0;
const X0: f32 = 300.0;
const Y0: f32 = 172.0;
const SPAN: f32 = 7200.0;

pub fn open(x: &mut Ctx) {
    if iptv::profile().is_none() {
        return x.push(crate::forms::tv_setup());
    }
    let here = x.film.as_ref().and_then(|f| f.channel()).map(|c| c.id.clone()).unwrap_or(store::text("laatste_zender"));
    let mut g = Gids { cats: vec![], cat: 0, list: Rc::default(), row: 0, at: now(), top: An::default(), left: An::default(), base: now() / 1800 * 1800, head: false, rev: 0, since: 0.0 };
    g.fill(true);
    if let Some(i) = g.list.iter().position(|c| c.id == here) {
        g.row = i;
        g.top = An::at(i.saturating_sub(3) as f32);
    }
    x.push(g);
}
/// Wat je met een programma kunt: kijken, opnemen of terugkijken.
pub fn program(x: &mut Ctx, c: &Channel, p: &Program) {
    let t = now();
    let when = format!("{}, {} – {}", day(p.start), hm(p.start), hm(p.stop));
    let mut w = Panel::new("programma  acties", [&p.title, &c.name, &when], c.logo.clone(), "tv");
    w.body = p.desc.clone();
    if p.start <= t && p.stop > t {
        let c = c.clone();
        w = w.link("play", "live kijken", move |x| film::watch(x, Rc::new(vec![c.clone()]), 0));
    }
    if p.start < t && c.archive > 0 && p.start > t - c.archive as i64 * 86400 {
        if let Some(u) = iptv::catchup(c, p.start, p.stop) {
            let (n, s) = (p.title.clone(), format!("{}   {when}", c.name));
            w = w.link("rew", "terugkijken vanaf het begin", move |x| film::play(x, &n, &s, &u, 0.0));
        }
    }
    if p.stop > t {
        let (u, s, e, n, ch) = (c.url.clone(), p.start, p.stop, p.title.clone(), c.name.clone());
        if opname::is_planned(&u, s) {
            w = w.link("stop", if opname::active(&u, s) { "opname stoppen" } else { "opname annuleren" }, move |x| {
                opname::cancel(&u, s);
                x.back();
                x.say("De opname gaat niet door");
            });
        } else {
            w = w.link("rec", "opnemen", move |x| {
                opname::plan(&n, &ch, &u, s, e);
                x.back();
                x.say(format!("“{n}” wordt opgenomen. Laat het Mediacentrum aanstaan."));
            });
        }
    }
    x.push(w);
}
fn day(t: i64) -> String {
    use chrono::{Datelike, TimeZone};
    let d = |t: i64| chrono::Local.timestamp_opt(t, 0).single().map(|d| d.date_naive());
    match (d(t), d(now())) {
        (Some(a), Some(b)) => match (a - b).num_days() {
            -1 => "gisteren".into(),
            0 => "vandaag".into(),
            1 => "morgen".into(),
            _ => format!("{} {} {}", DAYS[a.weekday().num_days_from_monday() as usize], a.day(), MONTHS[a.month0() as usize]),
        },
        _ => String::new(),
    }
}

impl Gids {
    fn fill(&mut self, first: bool) {
        self.rev = bieb::rev();
        let fav = store::list("tv_favorieten");
        bieb::read(|b| {
            let c = &b.catalog;
            self.cats = std::iter::once(("*".to_string(), "Alle zenders".to_string())).chain(c.live_cats.iter().cloned()).collect();
            if !fav.is_empty() {
                self.cats.insert(0, ("+".into(), "Favorieten".into()));
            }
            if first {
                self.cat = 0;
            }
            self.cat = self.cat.min(self.cats.len() - 1);
            let id = &self.cats[self.cat].0;
            self.list = Rc::new(c.channels.iter().filter(|x| id == "*" || (id == "+" && fav.contains(&x.id)) || x.cat == *id).cloned().collect());
        });
        self.row = self.row.min(self.list.len().saturating_sub(1));
    }
    fn cell(&self) -> Option<Program> {
        let c = self.list.get(self.row)?;
        bieb::read(|b| b.epg.at(&c.epg, self.at).cloned())
    }
}
impl Page for Gids {
    fn draw(&mut self, c: &mut Canvas, x: &mut Ctx, age: f32) {
        if self.rev != bieb::rev() {
            self.fill(false);
        }
        let e = ease(age, 0.0, 0.35);
        if e < 1.0 {
            x.moving = true;
        }
        title(c, "gids", age);
        c.push();
        c.alpha(e);
        let on = x.live && !self.head;
        // Groep, wisselen met links en rechts.
        let name = self.cats.get(self.cat).map(|c| c.1.clone()).unwrap_or_default();
        c.icon("chev-l", 62.0, 100.0, 14.0, if self.head { WHITE } else { TEAL });
        let w = c.text(&name, 82.0, 98.0, 27.0, W::Semibold, if self.head { WHITE } else { hex(0xBFE3F7) }, Align::L);
        c.icon("chev-r", 98.0 + w, 100.0, 14.0, if self.head { WHITE } else { TEAL });
        x.hot(c, r(40.0, 80.0, w + 80.0, 38.0), Hit(61, 0));

        if self.list.is_empty() {
            let (busy, err) = bieb::read(|b| (b.busy.get("iptv").cloned(), b.errors.get("iptv").cloned()));
            if busy.is_some() {
                spinner(c, x, c.w / 2.0, 360.0, 1.0);
            } else {
                c.para(&err.map(|e| format!("De zenders konden niet worden opgehaald: {e}.")).unwrap_or("In deze groep staan geen zenders.".into()), 211.0, 252.0, 660.0, 28.0, 35.0, W::Semilight, WHITE, 4);
            }
            c.pop();
            return;
        }
        self.top.to = (self.row as f32 - 3.0).clamp(0.0, (self.list.len() as f32 - ROWS as f32).max(0.0));
        let top = self.top.step(x, 13.0);
        self.left.to = (self.at - self.base) as f32;
        // De tijdbalk springt per half uur mee.
        let off = ((self.left.to - 600.0) / 1800.0).floor() * 1800.0;
        self.left.to = off.max(if self.at >= now() - 60 { 0.0 } else { -1e9 });
        let left = self.left.step(x, 11.0);
        let gw = c.w - X0 - 50.0;
        let px = gw / SPAN;
        let t0 = self.base + left as i64;
        let tx = |t: i64| X0 + ((t - self.base) as f32 - left) * px;

        c.text(&day(t0 + 900), 76.0, 150.0, 21.0, W::Regular, PALE, Align::L);
        c.push();
        c.clip(r(X0, 130.0, gw, 40.0), [0.0, 0.0, 20.0, 0.0]);
        for i in -1..6 {
            let t = t0 / 1800 * 1800 + i * 1800;
            c.text(&hm(t), tx(t) + 8.0, 150.0, 21.0, W::Semibold, hex(0xBFE3F7), Align::L);
        }
        c.pop();

        c.push();
        c.clip(r(0.0, Y0, c.w, ROWS as f32 * RH), [0.0; 4]);
        let sel = self.cell();
        for i in top as usize..(top as usize + ROWS + 1).min(self.list.len()) {
            let y = Y0 + (i as f32 - top) * RH;
            let ch = self.list[i].clone();
            let here = i == self.row;
            let q = r(60.0, y + 1.0, X0 - 62.0, RH - 2.0);
            c.grad_v(q, 0.0, al(hex(0x2A6CA3), if here { 0.75 } else { 0.42 }), al(hex(0x154B84), if here { 0.75 } else { 0.42 }));
            let mut lx = q.x + 12.0;
            if let Some(l) = &ch.logo {
                logo(c, x, l, r(q.x + 8.0, q.y + 7.0, 54.0, 36.0));
                lx = q.x + 72.0;
            }
            c.text_fit(&ch.name, lx, q.cy(), q.x + q.w - lx - 8.0, 20.0, if here { W::Semibold } else { W::Regular }, WHITE);
            x.hot(c, q, Hit(63, i));
            c.push();
            c.clip(r(X0, Y0, gw, ROWS as f32 * RH), [0.0; 4]);
            let progs = bieb::read(|b| b.epg.range(&ch.epg, t0, t0 + SPAN as i64 + 600).to_vec());
            if progs.is_empty() {
                let b = r(X0 + 1.0, y + 1.0, gw - 2.0, RH - 2.0);
                c.rect(b, 0.0, al(hex(0x0E3A6E), 0.55));
                if here && on {
                    glass(c, b.grow(-1.0), 1.0);
                }
                c.text("Geen programma-informatie", b.x + 10.0, b.cy(), 19.0, W::Regular, al(WHITE, 0.6), Align::L);
                x.hot(c, b, Hit(62, i * 10000));
            }
            for p in &progs {
                let (a, z) = (tx(p.start), tx(p.stop));
                let b = r(a + 1.0, y + 1.0, z - a - 2.0, RH - 2.0);
                let cur = here && sel.as_ref().is_some_and(|s| s.start == p.start);
                let live = p.start <= now() && p.stop > now();
                let past = p.stop <= now();
                let k = if live { 0.78 } else if past { 0.32 } else { 0.55 };
                c.grad_v(b, 0.0, al(hex(0x2F6FA6), k), al(hex(0x17508A), k));
                let vis = r(b.x.max(X0 + 1.0), b.y, (b.x + b.w).min(X0 + gw) - b.x.max(X0 + 1.0), b.h);
                if cur && on {
                    glass(c, vis.grow(-1.0), 1.0);
                }
                let rec = opname::is_planned(&ch.url, p.start);
                if rec {
                    c.icon("rec", vis.x + vis.w - 14.0, vis.cy(), 17.0, hex(0xE5392E));
                }
                let room = vis.w - 18.0 - if rec { 20.0 } else { 0.0 };
                if room > 14.0 {
                    c.text_fit(&p.title, vis.x + 9.0, vis.cy(), room, 20.0, if cur && on { W::Semibold } else { W::Regular }, al(WHITE, if past { 0.6 } else { 1.0 }));
                }
                x.hot(c, vis, Hit(62, i * 10000 + ((p.start - self.base) / 60 + 5000).clamp(0, 9999) as usize));
            }
            c.pop();
        }
        let nx = tx(now());
        if nx > X0 && nx < X0 + gw {
            c.rect(r(nx, Y0, 2.0, ROWS as f32 * RH), 0.0, al(hex(0xBFEBFF), 0.75));
        }
        c.pop();

        if on {
            let ch = self.list[self.row].clone();
            let k = ease(x.time - self.since, 0.05, 0.2);
            if k < 1.0 {
                x.moving = true;
            }
            c.alpha(k);
            let max = c.w - 211.0 - 250.0;
            match sel {
                Some(p) => {
                    c.text_fit(&p.title, 211.0, 564.0, max, 25.0, W::Semibold, WHITE);
                    c.text_fit(&format!("{}   {}, {} – {}", ch.name, day(p.start), hm(p.start), hm(p.stop)), 211.0, 593.0, max, 20.0, W::Regular, hex(0x9BD0F5));
                    c.para(&p.desc, 211.0, 620.0, max, 19.0, 24.0, W::Regular, al(WHITE, 0.85), 3);
                }
                None => {
                    c.text_fit(&ch.name, 211.0, 564.0, max, 25.0, W::Semibold, WHITE);
                }
            }
        }
        c.pop();
    }
    fn key(&mut self, k: Key, x: &mut Ctx) -> bool {
        let n = self.list.len();
        self.since = x.time;
        if self.head {
            match k {
                Key::Left | Key::Right => {
                    let m = self.cats.len().max(1);
                    self.cat = if k == Key::Right { (self.cat + 1) % m } else { (self.cat + m - 1) % m };
                    self.row = 0;
                    self.top = An::at(0.0);
                    self.fill(false);
                }
                Key::Down | Key::Enter => self.head = false,
                _ => return false,
            }
            x.tick();
            return true;
        }
        match k {
            Key::Up if self.row == 0 => self.head = true,
            Key::Up => self.row -= 1,
            Key::Down if self.row + 1 < n => self.row += 1,
            Key::PageUp => self.row = self.row.saturating_sub(ROWS),
            Key::PageDown => self.row = (self.row + ROWS).min(n.saturating_sub(1)),
            Key::Right => self.at = self.cell().map(|p| p.stop + 1).unwrap_or(self.at + 1800).min(now() + 7 * 86400),
            Key::Left => {
                let back = self.list.get(self.row).map(|c| c.archive as i64).unwrap_or(0) * 86400;
                let to = self.cell().map(|p| p.start - 1).unwrap_or(self.at - 1800);
                if to < now() && back == 0 {
                    // Geen archief: niet verder terug dan nu.
                    if self.at <= now() + 60 {
                        return false;
                    }
                    self.at = now();
                } else {
                    self.at = to.max(now() - back);
                }
            }
            Key::Enter => {
                x.tock();
                let Some(c) = self.list.get(self.row).cloned() else { return true };
                match self.cell() {
                    // Wat nu bezig is, gaat meteen aan.
                    Some(p) if p.start <= now() && p.stop > now() => film::watch(x, self.list.clone(), self.row),
                    Some(p) => program(x, &c, &p),
                    None => film::watch(x, self.list.clone(), self.row),
                }
                return true;
            }
            Key::Info | Key::Char('i') | Key::Char('r') => {
                if let (Some(c), Some(p)) = (self.list.get(self.row).cloned(), self.cell()) {
                    program(x, &c, &p);
                }
                return true;
            }
            _ => return false,
        }
        x.tick();
        true
    }
    fn hover(&mut self, h: Hit, x: &mut Ctx) {
        let old = (self.row, self.at, self.head);
        match h {
            Hit(61, _) => self.head = true,
            Hit(62, v) => {
                self.head = false;
                self.row = v / 10000;
                if v % 10000 > 0 {
                    self.at = (self.base + ((v % 10000) as i64 - 5000) * 60 + 60).max(self.base + self.left.to as i64);
                    if self.cell().is_some_and(|p| p.start <= now() && p.stop > now()) {
                        self.at = now();
                    }
                }
            }
            Hit(63, i) => {
                self.head = false;
                self.row = i;
                self.at = now();
            }
            _ => {}
        }
        if old != (self.row, self.at, self.head) {
            self.since = x.time;
        }
    }
    fn click(&mut self, h: Hit, x: &mut Ctx) {
        self.hover(h, x);
        self.key(if h.0 == 61 { Key::Right } else { Key::Enter }, x);
    }
}
