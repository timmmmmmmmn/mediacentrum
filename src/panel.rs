//! Detailpaneel (album, nummer, film, serie, zender) dat over het vorige scherm heen draait,
//! en het venstertje voor vragen.

use crate::bieb;
use crate::gfx::*;
use crate::text::W;
use crate::ui::*;

pub struct Line {
    pub text: String,
    pub right: String,
    pub act: Do,
    pub head: bool,
}
pub fn line(t: impl Into<String>, r: impl Into<String>, f: impl Fn(&mut Ctx) + 'static) -> Line {
    Line { text: t.into(), right: r.into(), act: act(f), head: false }
}
pub fn head(t: impl Into<String>) -> Line {
    Line { text: t.into(), right: String::new(), act: act(|_| ()), head: true }
}

type More = Box<dyn FnMut(&mut Panel)>;
pub struct Panel {
    pub title: String,
    pub lines: [String; 3],
    pub img: Option<String>,
    pub icon: &'static str,
    pub tall: bool,
    pub links: Vec<(&'static str, String, Do)>,
    pub body: String,
    pub list: Vec<Line>,
    pub stars: Option<String>,
    /// Wordt elk beeld aangeroepen tot het de rest van de gegevens heeft.
    pub more: Option<More>,
    pub loading: bool,
    /// Het andere blad (‹ › rechtsboven), zoals album en acties.
    pub alt: Option<Do>,
    sel: usize,
    scroll: An,
    ready: bool,
    since: f32,
}

impl Panel {
    pub fn new(title: &str, lines: [&str; 3], img: Option<String>, icon: &'static str) -> Panel {
        Panel { title: title.into(), lines: lines.map(String::from), img, icon, tall: false, links: vec![], body: String::new(), list: vec![], stars: None, more: None, loading: false, alt: None, sel: 0, scroll: An::default(), ready: false, since: 0.0 }
    }
    pub fn link(mut self, icon: &'static str, name: &str, f: impl Fn(&mut Ctx) + 'static) -> Panel {
        self.links.push((icon, name.into(), act(f)));
        self
    }
    fn total(&self) -> usize {
        self.links.len() + self.list.len()
    }
    fn skip(&self, i: usize) -> bool {
        i >= self.links.len() && self.list.get(i - self.links.len()).is_some_and(|l| l.head)
    }
}

const PX: f32 = 755.0;
const LH: f32 = 36.7;

impl Page for Panel {
    fn draw(&mut self, c: &mut Canvas, x: &mut Ctx, age: f32) {
        if let Some(mut m) = self.more.take() {
            m(self);
            if self.loading {
                self.more = Some(m);
            }
        }
        if !self.ready {
            // "Afspelen" staat meteen klaar.
            self.sel = self.links.iter().position(|l| l.0 == "play").unwrap_or(0);
            self.ready = true;
        }
        let e = ease(age, 0.0, 0.34);
        if e < 1.0 {
            x.moving = true;
        }
        let x0 = (c.w - PX) / 2.0;
        c.push();
        c.alpha((e * 1.4).min(1.0));
        c.xf.turn = (e < 1.0).then_some((x0, -(1.0 - e) * 1.05));
        let q = r(x0, 0.0, PX, 720.0);
        // Schaduw aan weerszijden.
        for (sx, d) in [(x0 - 46.0, 0), (x0 + PX, 1)] {
            let (a, b) = (al(hex(0x000818), if d == 0 { 0.0 } else { 0.55 }), al(hex(0x000818), if d == 0 { 0.55 } else { 0.0 }));
            c.grad4(r(sx, 0.0, 46.0, 720.0), 0.0, [a, b, a, b]);
        }
        c.grad4(r(q.x, 246.0, q.w, 474.0), 0.0, [hex(0x479FCD), hex(0x1B5480), hex(0x2A6A9B), hex(0x103A62)]);
        c.grad_v(r(q.x, 0.0, q.w, 118.0), 0.0, hex(0x2B4D7A), hex(0x3F7099));
        c.grad_v(r(q.x, 118.0, q.w, 129.0), 0.0, hex(0x3F7099), hex(0x173243));
        c.grad4(r(q.x, 0.0, q.w, 247.0), 0.0, [al(hex(0x0C2A50), 0.0), al(hex(0x0C2A50), 0.35), al(hex(0x061C33), 0.0), al(hex(0x061C33), 0.35)]);

        let tx = x0 + 79.0;
        c.push();
        c.clip(r(q.x, 20.0, q.w, 74.0), [0.0, 0.0, 0.0, 34.0]);
        let (a, b) = self.title.split_once("  ").map(|t| (t.0.to_string(), t.1.to_string())).unwrap_or((self.title.clone(), String::new()));
        let w = c.text(&a, tx, 62.0, 58.0, W::Light, al(WHITE, 0.93), Align::L);
        if self.alt.is_some() {
            let bw = c.text(&b, tx + w + 34.0, 67.0, 36.0, W::Light, al(WHITE, 0.55), Align::L);
            x.hot(c, r(tx + w + 20.0, 36.0, bw + 30.0, 56.0), Hit(24, 0));
        } else {
            c.text(&b, tx + w + 34.0, 62.0, 58.0, W::Light, al(WHITE, 0.93), Align::L);
        }
        c.pop();
        if self.alt.is_some() {
            c.icon("chev-l", x0 + 680.0, 65.0, 26.0, al(WHITE, 0.45));
            c.icon("chev-r", x0 + 718.0, 65.0, 26.0, WHITE);
            x.hot(c, r(x0 + 660.0, 44.0, 80.0, 44.0), Hit(24, 0));
        }
        let iw = if self.tall { 124.0 } else { 136.0 };
        let ih = if self.tall { 186.0 } else { 136.0 };
        let pic = r(x0 + PX - 24.0 - iw, 332.0 - ih, iw, ih);
        let tw = pic.x - tx - 14.0;
        for (i, (s, y, w)) in [(24.5, 131.0, W::Semibold), (22.0, 161.0, W::Regular), (18.0, 194.0, W::Regular)].into_iter().enumerate() {
            c.text_fit(&self.lines[i].clone(), tx, y, tw, s, w, WHITE);
        }
        if let Some(s) = self.stars.clone() {
            let w = c.width(&self.lines[2].clone(), 18.0, W::Regular);
            stars(c, x, tx + w + 14.0, 193.0, 17.0, bieb::stars(&s), 23);
        }
        c.push();
        c.shift(3.0, 4.0);
        c.glow(pic, 0.0, 14.0, al(hex(0x000A18), 0.6));
        c.pop();
        tile(c, x, self.img.clone().as_deref(), true, pic, self.icon, 0.0);

        // Linkjes en lijst schuiven samen.
        let nl = self.links.len();
        let mut body_h = 0.0;
        let body = if self.body.is_empty() { vec![] } else { c.wrap(&self.body.clone(), 21.0, W::Regular, PX - 150.0) };
        if !body.is_empty() {
            body_h = body.len().min(9) as f32 * 26.0 + 22.0;
        }
        let top = 275.0;
        let list_y = top + nl as f32 * 33.0 + 49.0;
        let y_of = |i: usize| if i < nl { top + i as f32 * 33.0 } else { list_y + body_h + (i - nl) as f32 * LH };
        let end = y_of(self.total().max(1) - 1);
        let want = (y_of(self.sel) - 470.0).clamp(0.0, (end - 640.0).max(0.0));
        self.scroll.to = want;
        let s = self.scroll.step(x, 13.0);
        c.push();
        c.clip(r(q.x, 247.0, q.w, 445.0), [0.0, if s > 1.0 { 24.0 } else { 0.0 }, 0.0, 40.0]);
        c.shift(0.0, -s);
        for i in 0..nl {
            let (icon, name) = (self.links[i].0, self.links[i].1.clone());
            link(c, x, icon, &name, x0 + 83.0, y_of(i), self.sel == i, hex(0x9ADAF4), Hit(21, i));
        }
        for (i, l) in body.iter().take(9).enumerate() {
            let t = if i == 8 && body.len() > 9 { format!("{l}…") } else { l.clone() };
            c.text(&t, tx, list_y + i as f32 * 26.0, 21.0, W::Regular, al(WHITE, 0.92), Align::L);
        }
        if self.loading {
            spinner(c, x, q.cx(), list_y + body_h + 60.0, 0.8);
        }
        for i in 0..self.list.len() {
            let y = y_of(nl + i);
            if y - s < 200.0 || y - s > 730.0 {
                continue;
            }
            let (t, rt, hd) = (self.list[i].text.clone(), self.list[i].right.clone(), self.list[i].head);
            if hd {
                c.text(&t, tx, y, 18.0, W::Semibold, hex(0x0B2A4C), Align::L);
                continue;
            }
            let on = self.sel == nl + i;
            let rw = c.width(&rt, 22.0, W::Regular);
            let max = PX - 79.0 - 50.0 - rw - 24.0;
            // Regels verschijnen van links naar rechts, net als vroeger.
            c.push();
            c.alpha(ease(age, 0.12 + i.min(14) as f32 * 0.012, 0.22));
            if on {
                c.text_run(&t, tx - 17.0, y, max + 17.0, 25.0, W::Semibold, WHITE, x.time - self.since);
                if c.width(&t, 25.0, W::Semibold) > max + 17.0 {
                    x.moving = true;
                }
            } else {
                c.text_fit(&t, tx, y, max, 22.5, W::Regular, hex(0xCFE6F5));
            }
            c.text(&rt, x0 + PX - 50.0, y, if on { 24.0 } else { 22.0 }, if on { W::Semibold } else { W::Regular }, if on { WHITE } else { hex(0xDCEBF6) }, Align::R);
            c.pop();
            x.hot(c, r(tx - 20.0, y - LH / 2.0, PX - 100.0, LH), Hit(21, nl + i));
        }
        c.pop();
        if end - s > 690.0 {
            c.icon("chev-d", x0 + 47.0, 663.0, 34.0, al(hex(0x9CCBEA), 0.75));
        }
        c.pop();
    }
    fn key(&mut self, k: Key, x: &mut Ctx) -> bool {
        let n = self.total();
        let old = self.sel;
        let step = |s: usize, d: i64| (s as i64 + d).clamp(0, n as i64 - 1) as usize;
        match k {
            _ if n == 0 => return false,
            Key::Up | Key::Down => {
                let d = if k == Key::Up { -1 } else { 1 };
                let mut t = step(self.sel, d);
                while self.skip(t) && t != 0 && t + 1 < n {
                    t = step(t, d);
                }
                if !self.skip(t) {
                    self.sel = t;
                }
            }
            Key::PageDown => self.sel = step(self.sel, 8),
            Key::PageUp => self.sel = step(self.sel, -8),
            Key::Enter => {
                x.tock();
                let f = if self.sel < self.links.len() { self.links[self.sel].2.clone() } else { self.list[self.sel - self.links.len()].act.clone() };
                f(x);
            }
            Key::Right | Key::Left if self.alt.is_some() => {
                x.back();
                x.tick();
                (self.alt.clone().unwrap())(x);
            }
            Key::Left => x.back(),
            _ => return false,
        }
        if old != self.sel {
            self.since = x.time;
            x.tick();
        }
        true
    }
    fn hover(&mut self, h: Hit, x: &mut Ctx) {
        if h.0 == 21 && self.sel != h.1 && !self.skip(h.1) {
            self.sel = h.1;
            self.since = x.time;
            x.tick();
        }
    }
    fn click(&mut self, h: Hit, x: &mut Ctx) {
        match h {
            Hit(21, _) => {
                self.hover(h, x);
                self.key(Key::Enter, x);
            }
            Hit(24, _) => {
                self.key(Key::Right, x);
            }
            Hit(23, n) => {
                if let Some(s) = &self.stars {
                    bieb::set_stars(s, n as u8 + 1);
                }
            }
            _ => {}
        }
    }
    fn overlay(&self) -> bool {
        true
    }
}

pub struct Dialog {
    title: String,
    text: String,
    buttons: Vec<(String, Do)>,
    sel: usize,
}
impl Dialog {
    /// Elke knop sluit het venstertje en doet dan zijn werk.
    pub fn new(title: &str, text: impl Into<String>, buttons: Vec<(&str, Do)>, sel: usize) -> Dialog {
        Dialog { title: title.to_uppercase(), text: text.into(), buttons: buttons.into_iter().map(|b| (b.0.to_string(), b.1)).collect(), sel }
    }
}
impl Page for Dialog {
    fn draw(&mut self, c: &mut Canvas, x: &mut Ctx, age: f32) {
        let lines = c.wrap(&self.text.clone(), 22.0, W::Regular, 474.0);
        let h = 86.0 + lines.len() as f32 * 26.0 + 42.0;
        let q = r(c.w - 559.0, 664.0 - h, 504.0, h);
        // Klapt open vanaf een smalle strook.
        let e = ease(age, 0.04, 0.30);
        if age < 0.7 {
            x.moving = true;
        }
        c.push();
        c.alpha((e * 2.0).min(1.0));
        c.xf.turn = (e < 1.0).then_some((q.cx(), (1.0 - e) * 1.5));
        c.glow(q, 4.0, 22.0, al(hex(0x000A20), 0.5));
        c.grad4(q, 4.0, [hex(0x4A86AA), hex(0x174672), hex(0x4E86A9), hex(0x153F67)]);
        c.stroke(q, 4.0, 3.0, al(hex(0xA9C9DC), 0.75), al(hex(0x7FA6C0), 0.6));
        c.alpha(ease(age, 0.28, 0.25));
        c.text(&self.title.clone(), q.x + 16.0, q.y + 33.0, 26.5, W::Semibold, hex(0x07214A), Align::L);
        for (i, l) in lines.iter().enumerate() {
            c.text(l, q.x + 16.0, q.y + 66.0 + i as f32 * 26.0, 22.0, W::Semibold, WHITE, Align::L);
        }
        let n = self.buttons.len() as f32;
        let bw = if n < 2.0 { 233.0 } else { (476.0 - (n - 1.0) * 10.0) / n };
        for i in 0..self.buttons.len() {
            let b = r(q.x + 490.0 - (n - i as f32) * (bw + 10.0) + 10.0, q.y + h - 60.0, bw, 47.0);
            let name = self.buttons[i].0.clone();
            if self.sel == i {
                glass(c, b, 1.0);
            } else {
                c.stroke(b, 4.0, 1.8, al(WHITE, 0.22), al(WHITE, 0.16));
            }
            let size = if n > 2.0 { 20.0 } else { 24.0 };
            let col = al(WHITE, if self.sel == i { 1.0 } else { 0.5 });
            let w = c.width(&name, size, W::Semibold);
            if w > bw - 16.0 {
                c.text_fit(&name, b.x + 8.0, b.cy(), bw - 14.0, size, W::Semibold, col);
            } else {
                c.text(&name, b.cx(), b.cy(), size, W::Semibold, col, Align::C);
            }
            x.hot(c, b, Hit(31, i));
        }
        c.pop();
    }
    fn key(&mut self, k: Key, x: &mut Ctx) -> bool {
        let n = self.buttons.len();
        match k {
            Key::Left | Key::Up => self.sel = self.sel.saturating_sub(1),
            Key::Right | Key::Down | Key::Tab => self.sel = (self.sel + 1).min(n - 1),
            Key::Enter => {
                x.back();
                x.tock();
                let f = self.buttons[self.sel].1.clone();
                f(x);
                return true;
            }
            Key::Back => return false,
            _ => return true,
        }
        x.tick();
        true
    }
    fn hover(&mut self, h: Hit, _: &mut Ctx) {
        if h.0 == 31 {
            self.sel = h.1;
        }
    }
    fn click(&mut self, h: Hit, x: &mut Ctx) {
        if h.0 == 31 {
            self.sel = h.1;
            self.key(Key::Enter, x);
        }
    }
    fn asks(&self) -> bool {
        true
    }
    fn overlay(&self) -> bool {
        true
    }
}
