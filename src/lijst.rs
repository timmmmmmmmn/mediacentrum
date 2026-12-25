//! Bibliotheekscherm: titel, linkjes, tabbladen en daaronder een eindeloos schuivend rooster.

use crate::bieb;
use crate::gfx::*;
use crate::text::W;
use crate::ui::*;
use std::rc::Rc;

#[derive(Clone)]
pub struct Item {
    pub title: String,
    pub line2: String,
    pub line3: String,
    pub img: Option<String>,
    pub icon: &'static str,
    /// Mapje: tot drie kleine voorbeelden.
    pub minis: Option<Vec<String>>,
    /// Logo's worden passend getoond in plaats van vullend.
    pub logo: bool,
    pub stars: Option<String>,
    pub act: Do,
}
impl Item {
    pub fn new(title: impl Into<String>, act: Do) -> Item {
        Item { title: title.into(), line2: String::new(), line3: String::new(), img: None, icon: "", minis: None, logo: false, stars: None, act }
    }
    pub fn sub(mut self, a: impl Into<String>, b: impl Into<String>) -> Item {
        self.line2 = a.into();
        self.line3 = b.into();
        self
    }
    pub fn img(mut self, i: Option<String>, icon: &'static str) -> Item {
        self.img = i;
        self.icon = icon;
        self
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    Songs,
    Covers,
    Photos,
    Posters,
}

#[derive(Clone)]
pub struct Tab {
    pub name: String,
    pub look: Look,
    pub build: Rc<dyn Fn() -> Vec<Item>>,
    pub empty: String,
}
pub fn tab(name: &str, look: Look, empty: &str, f: impl Fn() -> Vec<Item> + 'static) -> Tab {
    Tab { name: name.into(), look, build: Rc::new(f), empty: empty.into() }
}

#[derive(Clone, Copy, PartialEq)]
enum Focus {
    Link(usize),
    Tabs,
    Items,
}

pub struct Lijst {
    pub title: String,
    pub links: Vec<(&'static str, String, Do)>,
    pub tabs: Vec<Tab>,
    pub tab: usize,
    /// Onderdeel van de bibliotheek waarvan we "bezig" en fouten laten zien.
    pub busy: &'static [&'static str],
    focus: Focus,
    items: Vec<Item>,
    rev: u64,
    sel: usize,
    since: f32,
    tab_since: f32,
    scroll: An,
    tabs_x: An,
    tab_dir: f32,
    dim: An,
    pop: An,
    last: Option<usize>,
}

struct Geo {
    rows: usize,
    px: f32,
    py: f32,
    cw: f32,
    ch: f32,
    y0: f32,
    foot: f32,
}

impl Lijst {
    pub fn new(title: &str, links: Vec<(&'static str, &str, Do)>, tabs: Vec<Tab>, busy: &'static [&'static str]) -> Lijst {
        Lijst { title: title.into(), links: links.into_iter().map(|l| (l.0, l.1.to_string(), l.2)).collect(), tabs, tab: 0, busy, focus: Focus::Items, items: vec![], rev: 0, sel: 0, since: 0.0, tab_since: -9.0, scroll: An::default(), tabs_x: An::default(), tab_dir: 0.0, dim: An::default(), pop: An::at(0.0), last: None }
    }
    pub fn open_tab(mut self, i: usize) -> Lijst {
        self.tab = i;
        self
    }

    fn geo(&self) -> Geo {
        match self.tabs[self.tab].look {
            Look::Songs => Geo { rows: 4, px: 469.0, py: 65.7, cw: 450.0, ch: 60.0, y0: 217.0, foot: 573.0 },
            Look::Covers if self.items.len() <= 7 => Geo { rows: 1, px: 145.0, py: 143.0, cw: 143.0, ch: 143.0, y0: 228.0, foot: 440.0 },
            Look::Covers => Geo { rows: 3, px: 116.5, py: 116.5, cw: 115.0, ch: 115.0, y0: 191.0, foot: 573.0 },
            Look::Photos => Geo { rows: 3, px: 154.7, py: 116.5, cw: 153.0, ch: 114.5, y0: 191.0, foot: 573.0 },
            Look::Posters => Geo { rows: 2, px: 118.0, py: 175.0, cw: 116.5, ch: 173.5, y0: 191.0, foot: 573.0 },
        }
    }
    fn cols(&self, g: &Geo) -> usize {
        self.items.len().div_ceil(g.rows).max(1)
    }
    fn total(&self, g: &Geo) -> f32 {
        self.cols(g) as f32 * g.px + if g.rows == 4 { 40.0 } else { 65.0 }
    }

    fn rebuild(&mut self, x: &Ctx) {
        if self.rev == bieb::rev() {
            return;
        }
        let keep = self.items.get(self.sel).map(|i| (i.title.clone(), i.line2.clone()));
        let first = self.rev == 0;
        self.rev = bieb::rev();
        self.items = (self.tabs[self.tab].build)();
        if let Some(k) = keep {
            if let Some(i) = self.items.iter().position(|i| i.title == k.0 && i.line2 == k.1) {
                self.sel = i;
            }
        }
        self.sel = self.sel.min(self.items.len().saturating_sub(1));
        let g = self.geo();
        self.scroll = An::at((self.sel / g.rows) as f32 * g.px);
        if first {
            self.since = x.time;
        }
    }

    fn select(&mut self, i: usize, x: &mut Ctx) {
        if self.sel == i {
            return;
        }
        x.tick();
        self.last = Some(self.sel);
        self.sel = i;
        self.since = x.time;
        self.pop.v = 0.0;
    }

    /// Kolommen opschuiven, met de kortste weg rond als je over het eind gaat.
    fn go_col(&mut self, d: i64, x: &mut Ctx) {
        let g = self.geo();
        let (n, cols) = (self.items.len(), self.cols(&g) as i64);
        if n == 0 {
            return;
        }
        let (col, row) = ((self.sel / g.rows) as i64, self.sel % g.rows);
        let to = col + d;
        let wrap = to.rem_euclid(cols);
        if to != wrap {
            if d.abs() > 1 {
                return self.go_col(if d > 0 { cols - 1 - col } else { -col }, x);
            }
            if cols == 1 {
                return;
            }
            // Doorrollen: de positie een hele ronde verschuiven zodat hij gewoon doorglijdt.
            self.scroll.v += if to < 0 { self.total(&g) } else { -self.total(&g) };
        }
        self.scroll.to = wrap as f32 * g.px;
        self.select((wrap as usize * g.rows + row).min(n - 1), x);
    }

    fn set_tab(&mut self, i: usize, dir: f32, x: &mut Ctx) {
        if i == self.tab {
            return;
        }
        x.tick();
        self.tab = i;
        self.tab_dir = dir;
        self.tab_since = x.time;
        self.tabs_x = An { v: dir, to: 0.0 };
        self.items.clear();
        self.sel = 0;
        self.rev = 0;
        self.scroll = An::at(0.0);
    }

    fn draw_tabs(&mut self, c: &mut Canvas, x: &mut Ctx, on: bool) {
        let n = self.tabs.len();
        let y = 149.0;
        const GAP: f32 = 62.0;
        let w: Vec<f32> = self.tabs.iter().map(|t| c.width(&t.name, 22.5, W::Regular)).collect();
        let slide = self.tabs_x.step(x, 12.0);
        let cur = self.tab;
        let name = self.tabs[cur].name.clone();
        let sw = c.width(&name, 27.0, W::Semibold);
        let step = w[(cur + n - 1) % n] + GAP;
        let col = if on { SOFT } else { al(TEAL, 0.95) };
        c.push();
        c.clip(r(0.0, 120.0, c.w, 60.0), [20.0, 0.0, 60.0, 0.0]);
        c.shift(slide * if slide > 0.0 { step } else { w[(cur + 1) % n] + GAP }, 0.0);
        let near = 1.0 - slide.abs().min(1.0);
        c.text(&name, 211.0, y, 22.5 + 4.5 * near, if near > 0.5 { W::Semibold } else { W::Regular }, if on { WHITE } else { hex(0xBFE3F7) }, Align::L);
        let a = near * near;
        let ac = if on { WHITE } else { hex(0x9FD6EE) };
        if n > 1 {
            c.icon("chev-l", 195.0, y + 3.0, 13.0, al(ac, a));
            c.icon("chev-r", 211.0 + sw + 17.0, y + 3.0, 13.0, al(ac, a));
        }
        x.hot(c, r(180.0, y - 20.0, sw + 60.0, 40.0), Hit(12, cur));
        // Naar rechts: de volgende tabbladen en, na een grotere sprong, weer van voren af aan.
        let mut px = 211.0 + sw + GAP;
        for k in 1..=n * 2 {
            let i = (cur + k) % n;
            if i == 0 && n > 1 {
                px += 140.0;
            }
            if px > c.w + 60.0 || (n <= 4 && k >= n) {
                break;
            }
            if i != cur || k > n {
                c.text(&self.tabs[i].name.clone(), px, y, 22.5, W::Regular, col, Align::L);
                x.hot(c, r(px - 20.0, y - 20.0, w[i] + 40.0, 40.0), Hit(12, i));
            }
            px += w[i] + GAP;
        }
        // Naar links loopt het gewoon door.
        let mut px = 211.0 - GAP + 1.0;
        for k in 1..n {
            let i = (cur + n - k) % n;
            if i == n - 1 {
                px -= 140.0;
            }
            px -= w[i];
            if px + w[i] < -40.0 || (n <= 4 && i > cur) {
                break;
            }
            c.text(&self.tabs[i].name.clone(), px, y, 22.5, W::Regular, col, Align::L);
            x.hot(c, r(px - 20.0, y - 20.0, w[i] + 40.0, 40.0), Hit(12, i));
            px -= GAP;
        }
        c.pop();
    }

    fn cell(&self, c: &mut Canvas, x: &mut Ctx, it: &Item, q: R, look: Look, on: bool, small: bool) {
        if let Some(m) = &it.minis {
            // Mapje: één groot en twee kleine voorbeelden, met de naam eronder.
            c.grad4(q, 0.0, if on { [hex(0x3F8DB5), hex(0x2F76A4), hex(0x3A86B0), hex(0x215F92)] } else { [al(hex(0x1C4C86), 0.92), al(hex(0x1B5794), 0.92), al(hex(0x215A92), 0.92), al(hex(0x2A72A8), 0.92)] });
            let k = q.w / 153.0;
            let slot = [r(q.x + 7.0 * k, q.y + 7.0 * k, 93.0 * k, 70.0 * k), r(q.x + 104.0 * k, q.y + 7.0 * k, 42.0 * k, 33.0 * k), r(q.x + 104.0 * k, q.y + 44.0 * k, 42.0 * k, 33.0 * k)];
            for (i, s) in slot.iter().enumerate() {
                c.rect(*s, 0.0, al(hex(0x0C2F63), 0.75));
                if let Some(k) = m.get(i) {
                    tile(c, x, Some(k), false, *s, "photo", 0.0);
                }
            }
            c.text_fit(&it.title, q.x + 9.0 * k, q.y + 95.0 * k, q.w - 18.0 * k, 20.0 * k, if on { W::Semibold } else { W::Regular }, WHITE);
            return;
        }
        if it.logo {
            c.grad4(q, 0.0, if on { [hex(0x3F8DB5), hex(0x2F76A4), hex(0x3A86B0), hex(0x215F92)] } else { [al(hex(0x1C4C86), 0.9), al(hex(0x1B5794), 0.9), al(hex(0x215A92), 0.9), al(hex(0x2A72A8), 0.9)] });
            let got = it.img.as_deref().is_some_and(|k| logo(c, x, k, r(q.x + q.w * 0.16, q.y + q.h * 0.10, q.w * 0.68, q.h * 0.55)));
            if !got {
                c.icon(it.icon, q.cx(), q.y + q.h * 0.36, q.h * 0.36, al(WHITE, 0.4));
            }
            c.text_fit(&it.title, q.x + 8.0, q.y + q.h * 0.84, q.w - 14.0, q.h * 0.155, W::Regular, WHITE);
            return;
        }
        tile(c, x, it.img.as_deref(), false, q, it.icon, 0.0);
        let plain = it.img.is_none() || it.img.as_deref().is_some_and(|k| x.img.failed(k, false));
        if plain && !small {
            let s = if look == Look::Posters { 17.0 } else { 16.0 };
            c.para(&it.title, q.x + 8.0, q.y + 16.0, q.w - 14.0, s, s * 1.25, W::Regular, WHITE, 4);
        }
    }

    fn draw_items(&mut self, c: &mut Canvas, x: &mut Ctx, age: f32) {
        let g = self.geo();
        let look = self.tabs[self.tab].look;
        let on = self.focus == Focus::Items && x.live;
        let scroll = self.scroll.step(x, 12.0);
        self.pop.to = if self.focus == Focus::Items { 1.0 } else { 0.0 };
        let pop = self.pop.step(x, 18.0);
        let total = self.total(&g);
        let loops = total > c.w - 160.0 && self.cols(&g) > 2;
        let fast = (x.time - self.tab_since).min(age);
        let mut top: Option<(R, usize)> = None;
        c.push();
        if look == Look::Songs {
            // De lichte banen boven en onder de lijst.
            for (y, h, d) in [(191.0, 26.0, -1.0), (543.0, 60.0, 1.0)] {
                let (a, b) = (al(hex(0x6FA6D8), 0.13), al(hex(0x6FA6D8), 0.0));
                let q = r(0.0, if d < 0.0 { y - h } else { y }, c.w, h);
                let (t, bt) = if d < 0.0 { (b, a) } else { (a, b) };
                c.push();
                c.clip(q, [200.0, 0.0, 200.0, 0.0]);
                c.grad_v(q, 0.0, t, bt);
                c.pop();
            }
        }
        for lap in if loops { -1..=1 } else { 0..=0 } {
            let base = 211.0 - scroll + lap as f32 * total;
            let from = ((-g.cw - 40.0 - base) / g.px).floor().max(0.0) as usize;
            let to = (((c.w + 40.0 - base) / g.px).ceil().max(0.0) as usize).min(self.cols(&g));
            for i in from * g.rows..(to * g.rows).min(self.items.len()) {
                let (col, row) = (i / g.rows, i % g.rows);
                let q = r(base + col as f32 * g.px, g.y0 + row as f32 * g.py, g.cw, g.ch);
                // Bij het openen groeien de tegels één voor één op hun plek.
                let e = ease(fast, 0.10 + (col as f32 * 1.7 + row as f32 * 2.3 + (i * 7 % 5) as f32) * 0.012, 0.28);
                if e < 1.0 {
                    x.moving = true;
                }
                let it = self.items[i].clone();
                let sel = i == self.sel && lap == 0;
                if look == Look::Songs {
                    c.push();
                    c.alpha(e);
                    let s = sel && on;
                    let px = q.x - if s { 16.0 } else { 0.0 };
                    let size = if s { 32.5 } else { 28.0 };
                    let y = q.cy();
                    let col = if s { WHITE } else { al(hex(0x8DBBE6), 0.78) };
                    if s && c.width(&it.title, size, W::Semibold) > g.cw - 4.0 {
                        c.text_run(&it.title, px, y, g.cw - 10.0, size, W::Semibold, col, x.time - self.since);
                        x.moving = true;
                    } else {
                        c.text_fit(&it.title, px, y, g.cw - 14.0, size, if s { W::Semibold } else { W::Regular }, col);
                    }
                    c.pop();
                    x.hot(c, r(q.x - 16.0, q.y, g.cw, g.py), Hit(13, i));
                    continue;
                }
                if sel && pop > 0.01 && self.focus == Focus::Items {
                    top = Some((q, i));
                    x.hot(c, q, Hit(13, i));
                    continue;
                }
                c.push();
                c.alpha(e);
                c.zoom(0.62 + 0.38 * e, q.cx(), q.cy());
                self.cell(c, x, &it, q, look, false, false);
                if g.rows == 1 {
                    c.push();
                    c.clip(r(q.x, q.y + q.h, q.w - 3.0, 64.0), [0.0, 0.0, 16.0, 0.0]);
                    for (n, l) in c.wrap(&it.title, 19.0, W::Regular, q.w - 6.0).iter().take(2).enumerate() {
                        c.text(l, q.x + 1.0, q.y + q.h + 15.0 + n as f32 * 23.0, 19.0, W::Regular, hex(0xC4DDF2), Align::L);
                    }
                    c.pop();
                }
                c.pop();
                x.hot(c, q, Hit(13, i));
            }
        }
        if let Some((q, i)) = top {
            let it = self.items[i].clone();
            let grow = if g.ch > 160.0 { 0.12 } else { 0.27 };
            let k = 1.0 + grow * pop;
            let e = ease(fast, 0.10, 0.28);
            // Aan de rand niet buiten het veld: onderste rij groeit omhoog, eerste omlaag.
            let row = i % g.rows;
            let cy = if g.rows == 1 { q.cy() + 14.0 * pop } else if row == 0 { q.cy() + 6.0 * pop } else if row + 1 == g.rows { q.cy() - 6.0 * pop } else { q.cy() };
            let b = r(q.cx() - q.w * k / 2.0, cy - q.h * k / 2.0, q.w * k, q.h * k);
            c.push();
            c.alpha(e);
            c.push();
            c.shift(5.0, 7.0);
            c.glow(b, 3.0, 18.0, al(hex(0x000A20), 0.6 * pop));
            c.pop();
            c.glow(b.grow(3.0), 5.0, 11.0, al(hex(0x8FD4FF), 0.35 * pop));
            c.rect(b.grow(4.0), 5.0, al(hex(0x1B4672), pop));
            self.cell(c, x, &it, b, look, true, false);
            c.stroke(b.grow(4.5), 5.0, 2.4, al(hex(0xE6F0F7), pop), al(hex(0xA9C4D8), pop));
            c.pop();
        }
        c.pop();

        // Regels over het gekozene.
        if let Some(it) = self.items.get(self.sel).cloned() {
            let k = ease(x.time - self.since, 0.12, 0.25) * ease(fast, 0.3, 0.3);
            if k < 1.0 {
                x.moving = true;
            }
            if self.focus == Focus::Items {
                c.push();
                c.alpha(k);
                let shift = if g.rows == 1 { 24.0 } else { 0.0 };
                let mut y = g.foot + shift;
                let max = c.w - 211.0 - 200.0;
                c.text_fit(&it.title, 211.0, y, max, 25.0, W::Semibold, WHITE);
                y += 30.0;
                if !it.line2.is_empty() {
                    let n = c.para(&it.line2, 211.0, y, max, 21.5, 26.0, W::Regular, hex(0x9BD0F5), 2);
                    y += 26.0 * n as f32 + 2.0;
                }
                if let Some(s) = &it.stars {
                    stars(c, x, 212.0, y, 20.0, bieb::stars(s), 14);
                } else if !it.line3.is_empty() && y < 662.0 {
                    c.text_fit(&it.line3, 211.0, y, max, 21.5, W::Regular, hex(0x9BD0F5));
                }
                c.pop();
            }
            // Teller rechtsonder: 1|24.
            let (a, b) = ((self.sel + 1).to_string(), self.items.len().to_string());
            let rx = c.w - 104.0;
            let bw = c.width(&b, 22.5, W::Regular);
            c.push();
            c.alpha(ease(fast, 0.35, 0.3));
            c.text(&b, rx, 639.0, 22.5, W::Regular, hex(0x7FC0E8), Align::R);
            c.rect(r(rx - bw - 9.0, 626.0, 1.6, 26.0), 0.0, hex(0x9CC9E8));
            c.text(&a, rx - bw - 15.0, 639.0, 22.5, W::Semibold, WHITE, Align::R);
            c.pop();
        }
    }
}

impl Page for Lijst {
    fn draw(&mut self, c: &mut Canvas, x: &mut Ctx, age: f32) {
        self.rebuild(x);
        if age < 0.9 || x.time - self.tab_since < 0.6 {
            x.moving = true;
        }
        self.dim.to = if self.focus == Focus::Items { 0.0 } else { 1.0 };
        let dim = self.dim.step(x, 11.0);

        c.push();
        let e = ease(age, 0.0, 0.35);
        c.zoom(0.95 + 0.05 * e - 0.05 * dim, 470.0, 380.0);
        c.alpha(1.0 - 0.6 * dim);
        if dim > 0.01 {
            c.clip(r(-60.0, 100.0, c.w + 120.0, 620.0), [0.0, 0.0, 0.0, 240.0 * dim]);
        }
        if self.items.is_empty() {
            let (busy, err) = bieb::read(|b| (self.busy.iter().find_map(|k| b.busy.get(k).cloned()), self.busy.iter().find_map(|k| b.errors.get(k).cloned())));
            c.push();
            c.alpha(ease(age.min(x.time - self.tab_since), 0.1, 0.3));
            if let Some(b) = busy {
                spinner(c, x, c.w / 2.0, 355.0, 1.0);
                c.text(&b, c.w / 2.0, 410.0, 22.0, W::Regular, al(SOFT, 0.8), Align::C);
            } else {
                let t = match err {
                    Some(e) => format!("Het ophalen is niet gelukt: {e}."),
                    None => self.tabs[self.tab].empty.clone(),
                };
                c.para(&t, 211.0, 252.0, 660.0, 28.0, 35.0, W::Semilight, WHITE, 8);
            }
            c.pop();
        } else {
            self.draw_items(c, x, age);
        }
        c.pop();

        title(c, &self.title, age);
        // Eerst de inhoud, dan de tabbladen, dan de linkjes: zelfde volgorde als vroeger.
        c.push();
        c.alpha(ease(age, 0.28, 0.3));
        c.shift((1.0 - ease(age, 0.28, 0.4)) * 60.0, 0.0);
        if self.tabs.len() > 1 || !self.tabs[0].name.is_empty() {
            self.draw_tabs(c, x, self.focus == Focus::Tabs);
        }
        c.pop();
        c.push();
        c.alpha(ease(age, 0.42, 0.3));
        let n = self.links.len();
        for i in 0..n {
            let (icon, name) = (self.links[i].0, self.links[i].1.clone());
            link(c, x, icon, &name, 211.0, 110.0 - (n - 1 - i) as f32 * 33.0, self.focus == Focus::Link(i), if self.focus == Focus::Tabs { al(TEAL, 0.8) } else { TEAL }, Hit(11, i));
        }
        c.pop();
    }

    fn key(&mut self, k: Key, x: &mut Ctx) -> bool {
        let links = self.links.len();
        let g = self.geo();
        match (self.focus, k) {
            (Focus::Link(i), Key::Up) if i > 0 => {
                self.focus = Focus::Link(i - 1);
                x.tick();
            }
            (Focus::Link(_), Key::Up) => return false,
            (Focus::Link(i), Key::Down) => {
                self.focus = if i + 1 < links { Focus::Link(i + 1) } else if self.tabs.len() > 1 { Focus::Tabs } else { Focus::Items };
                x.tick();
            }
            (Focus::Link(i), Key::Enter) => {
                x.tock();
                let f = self.links[i].2.clone();
                f(x);
            }
            (Focus::Tabs, Key::Left | Key::Right) => {
                let n = self.tabs.len();
                let r = k == Key::Right;
                self.set_tab(if r { (self.tab + 1) % n } else { (self.tab + n - 1) % n }, if r { 1.0 } else { -1.0 }, x);
            }
            (Focus::Tabs, Key::Down | Key::Enter) => {
                self.rebuild(x);
                if !self.items.is_empty() {
                    self.focus = Focus::Items;
                    self.since = x.time;
                    x.tick();
                }
            }
            (Focus::Tabs, Key::Up) if links > 0 => {
                self.focus = Focus::Link(links - 1);
                x.tick();
            }
            (Focus::Items, Key::Up) => {
                if self.sel % g.rows == 0 || self.items.is_empty() {
                    if self.tabs.len() > 1 {
                        self.focus = Focus::Tabs;
                    } else if links > 0 {
                        self.focus = Focus::Link(links - 1);
                    } else {
                        return false;
                    }
                    x.tick();
                } else {
                    self.select(self.sel - 1, x);
                }
            }
            (Focus::Items, Key::Down) => {
                if self.sel % g.rows + 1 < g.rows && self.sel + 1 < self.items.len() {
                    self.select(self.sel + 1, x);
                } else {
                    return false;
                }
            }
            (Focus::Items, Key::Left) => self.go_col(-1, x),
            (Focus::Items, Key::Right) => self.go_col(1, x),
            (_, Key::PageDown) => self.go_col(5, x),
            (_, Key::PageUp) => self.go_col(-5, x),
            (Focus::Items, Key::Enter) => {
                if let Some(i) = self.items.get(self.sel) {
                    x.tock();
                    let f = i.act.clone();
                    f(x);
                }
            }
            // Een letter typen springt naar die letter.
            (_, Key::Char(ch)) if ch.is_alphanumeric() && !self.items.is_empty() => {
                let ch = ch.to_lowercase().to_string();
                let n = self.items.len();
                if let Some(i) = (1..=n).map(|d| (self.sel + d) % n).find(|i| self.items[*i].title.to_lowercase().starts_with(&ch)) {
                    self.focus = Focus::Items;
                    self.scroll.to = (i / g.rows) as f32 * g.px;
                    self.select(i, x);
                }
            }
            (_, Key::Char(ch)) if ('1'..='5').contains(&ch) => {}
            _ => return false,
        }
        true
    }
    fn hover(&mut self, h: Hit, x: &mut Ctx) {
        match h {
            Hit(11, i) => {
                if self.focus != Focus::Link(i) {
                    x.tick();
                }
                self.focus = Focus::Link(i);
            }
            Hit(12, _) => self.focus = Focus::Tabs,
            Hit(13, i) => {
                if self.focus != Focus::Items {
                    self.focus = Focus::Items;
                    self.since = x.time;
                }
                self.select(i, x);
            }
            _ => {}
        }
    }
    fn click(&mut self, h: Hit, x: &mut Ctx) {
        match h {
            Hit(12, i) => {
                if i != self.tab {
                    let d = if i > self.tab { 1.0 } else { -1.0 };
                    self.set_tab(i, d, x);
                }
                self.focus = Focus::Tabs;
            }
            Hit(14, n) => {
                if let Some(s) = self.items.get(self.sel).and_then(|i| i.stars.clone()) {
                    bieb::set_stars(&s, n as u8 + 1);
                }
            }
            _ => {
                self.hover(h, x);
                self.key(Key::Enter, x);
            }
        }
    }
    fn wheel(&mut self, d: i32, x: &mut Ctx) {
        // Rollen schuift het rooster, ook als de muis ergens boven hangt.
        self.focus = Focus::Items;
        self.go_col(-d as i64, x);
    }
    fn inset(&self) -> bool {
        true
    }
}
