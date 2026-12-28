//! De app zelf, los van het venster: stapel schermen, bediening en de knoppen langs de rand.

use crate::audio::{Audio, Blip};
use crate::gfx::*;
use crate::images::Images;
use crate::now::Wall;
use crate::speler::Speler;
use crate::start::Start;
use crate::text::W;
use crate::ui::*;
use crate::{film, store};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

pub enum Want {
    Quit,
    Minimize,
    Fullscreen,
}
pub struct App {
    pub x: Ctx,
    stack: Vec<(Box<dyn Page>, f32)>,
    closing: Option<(Box<dyn Page>, f32)>,
    wall: Wall,
    bar: An,
    inset: bool,
    second: f32,
    hover: Option<Hit>,
    pub want: Vec<Want>,
}
const BACK: usize = 0;
const HOME: usize = 1;
const INSET: usize = 50;
/// Knoppenbalk rechtsonder: plaats, pictogram.
const BAR: [(f32, &str); 14] = [(766.0, "rec"), (806.0, "list"), (845.0, "minus"), (884.0, "plus"), (927.0, "stop"), (970.0, "rew"), (1010.0, "prev"), (1051.0, "play"), (1092.0, "next"), (1131.0, "ffw"), (1175.0, "vol"), (1214.0, "minus"), (1254.0, "plus"), (-1.0, "")];

/// De groene knop. Staat er een eigen plaatje in de map `beeld`, dan wordt dat gebruikt.
fn button_orb(c: &mut Canvas, x: &mut Ctx, px: f32, py: f32, d: f32, live: bool) {
    thread_local!(static OWN: [Option<String>; 2] = ["knop", "knop-grijs"].map(|n| {
        let p = store::sub("beeld").join(format!("{n}.png"));
        p.exists().then(|| p.to_string_lossy().into_owned())
    }));
    if let Some(i) = OWN.with(|o| o[!live as usize].clone()).and_then(|k| x.picture(&k, true)) {
        return c.image(i.id, r(px - d, py - d, 2.0 * d, 2.0 * d), 0.0, WHITE);
    }
    orb(c, px, py, d, live);
}
/// Terugknop: blauw als je terug kunt, anders grijs.
fn back_button(c: &mut Canvas, live: bool) {
    let q = r(18.0, 14.0, 26.0, 26.0);
    let (a, b, t, e) = if live { (0xB9DDF6, 0x4F97D2, 0x17508F, 0x4FA9E6) } else { (0xDFDFE1, 0xA3A2A6, 0x68656B, 0xBDBCC0) };
    c.grad_v(q, 13.0, hex(t), hex(e));
    c.push();
    c.clip(r(q.x, q.y, q.w, 13.0), [0.0; 4]);
    c.grad_v(q, 13.0, hex(a), hex(b));
    c.pop();
    c.stroke(q, 13.0, 1.0, al(WHITE, 0.6), al(WHITE, 0.35));
    c.icon("back", 30.5, 27.0, 17.0, hex(0xF1F1F3));
}

pub fn orb(c: &mut Canvas, x: f32, y: f32, d: f32, live: bool) {
    let q = r(x - d, y - d, 2.0 * d, 2.0 * d);
    let (a, b, g) = if live { (hex(0xA6E26A), hex(0x1F7A1D), hex(0x7DE05A)) } else { (hex(0x9AA4AE), hex(0x47515C), hex(0x7F8B96)) };
    c.glow(q, d, d * 0.4, al(g, 0.45));
    c.grad_v(q, d, a, b);
    c.grad_v(r(x - d * 0.78, y - d * 0.93, d * 1.56, d * 0.95), d * 0.6, al(WHITE, 0.62), al(WHITE, 0.05));
    c.icon("orb", x + 1.0, y + 0.5, d * 1.15, WHITE);
    c.stroke(q, d, 1.0, al(WHITE, 0.55), al(hex(0x0A3A10), 0.5));
}

impl App {
    pub fn new(audio: Arc<Audio>) -> App {
        let x = Ctx { img: Images::new(), speler: Speler::new(audio.clone()), audio, film: None, time: 0.0, dt: 0.0, mouse: (-1.0, -1.0), mouse_seen: -99.0, live: true, hots: vec![], todo: vec![], toast: None, moving: true, fullscreen: false };
        App { x, stack: vec![(Box::new(Start::new()), 0.0)], closing: None, wall: Wall::new(), bar: An::default(), inset: false, second: 0.0, hover: None, want: vec![] }
    }
    pub fn typing(&self) -> bool {
        self.stack.last().is_some_and(|p| p.0.typing())
    }
    pub fn film_open(&self) -> bool {
        self.x.film.is_some()
    }
    fn shows_inset(&self) -> bool {
        self.stack.last().is_some_and(|p| p.0.inset()) && (self.x.speler.active() || self.x.film.is_some())
    }

    fn run(&mut self) {
        for t in std::mem::take(&mut self.x.todo) {
            self.inset = false;
            self.hover = None;
            match t {
                Cmd::Push(p) => {
                    // Hetzelfde scherm niet twee keer stapelen.
                    if p.is_film() {
                        self.stack.retain(|q| !q.0.is_film());
                    }
                    self.stack.push((p, self.x.time));
                }
                Cmd::Swap(p) => {
                    self.stack.pop();
                    self.stack.push((p, self.x.time));
                }
                Cmd::Back => self.back(),
                Cmd::Home => {
                    self.stack.truncate(1);
                    self.stack[0].1 = self.x.time;
                }
                Cmd::Quit => self.want.push(Want::Quit),
                Cmd::Minimize => self.want.push(Want::Minimize),
                Cmd::Fullscreen => self.want.push(Want::Fullscreen),
            }
        }
    }
    fn back(&mut self) {
        if self.stack.len() < 2 {
            return;
        }
        let (p, _) = self.stack.pop().unwrap();
        if p.overlay() {
            self.closing = Some((p, self.x.time));
        } else if let Some(l) = self.stack.last_mut() {
            l.1 = self.x.time - 0.12;
        }
    }

    pub fn update(&mut self, g: &mut Gfx, dt: f32) {
        self.x.time += dt;
        self.x.dt = dt;
        self.x.moving = false;
        if self.x.img.pump(g, self.x.time) {
            self.x.moving = true;
        }
        if let Some(f) = &mut self.x.film {
            if f.pump(g) {
                self.x.moving = true;
            }
        }
        if let Some(m) = self.x.speler.tick() {
            self.x.say(m);
        }
        if self.x.time - self.second > 1.0 {
            self.second = self.x.time;
            crate::opname::tick();
            if let Some(s) = crate::update::news() {
                self.x.say(s);
            }
            if crate::update::READY.load(std::sync::atomic::Ordering::Relaxed) {
                self.want.push(Want::Quit);
            }
            // Alleen in het menu Start vragen, nooit midden in een film.
            if self.stack.len() == 1 {
                if let Some(n) = crate::update::found() {
                    let v = n.version.clone();
                    self.x.push(crate::panel::Dialog::new("Update beschikbaar", format!("Mediacentrum {v} staat klaar. De app sluit even af en opent daarna weer. Je logins en instellingen blijven staan."), vec![("Nu bijwerken", act(move |_| crate::update::install(n.clone()))), ("Later", act(|_| ()))], 0));
                }
            }
            if let Some(f) = &mut self.x.film {
                f.tick();
            }
        }
        self.run();
    }

    pub fn draw(&mut self, c: &mut Canvas) {
        let x = &mut self.x;
        x.hots.clear();
        let top = self.stack.len() - 1;
        let base = (0..=top).rev().find(|i| !self.stack[*i].0.overlay()).unwrap_or(0);
        let bare = self.stack[base].0.bare();
        if !bare {
            c.background(1.0);
            if let Some(f) = x.film.as_ref().filter(|f| f.shown) {
                // De film loopt achter het menu door, onder een blauwe waas.
                f.draw(c, f.fit(r(0.0, 0.0, c.w, 720.0)), 1.0);
                c.grad4(r(0.0, 0.0, c.w, 720.0), 0.0, [al(hex(0x06204C), 0.86), al(hex(0x0C3A78), 0.72), al(hex(0x072A60), 0.88), al(hex(0x0F4C86), 0.76)]);
            }
        }
        let wall = if bare || x.film.is_some() { 0 } else { self.stack[base].0.wall() };
        self.wall.draw(c, x, wall);
        for i in base..=top {
            x.live = i == top && !self.inset;
            let age = x.time - self.stack[i].1;
            if i > base {
                let d = self.stack[i].0.overlay() as u8 as f32 * ease(age, 0.0, 0.3);
                c.rect(r(0.0, 0.0, c.w, 720.0), 0.0, al(hex(0x041A40), 0.45 * d));
            }
            c.push();
            self.stack[i].0.draw(c, x, age);
            c.pop();
        }
        if let Some((p, t)) = &mut self.closing {
            let k = (x.time - *t) / 0.18;
            if k >= 1.0 {
                self.closing = None;
            } else {
                x.moving = true;
                x.live = false;
                c.push();
                c.alpha(1.0 - k);
                p.draw(c, x, 9.0);
                c.pop();
            }
        }
        x.live = true;
        let dialog = top > base;
        if self.shows_inset() && !dialog {
            self.draw_inset(c);
        }
        let asks = self.stack[top].0.asks();
        self.chrome(c, base == 0 && !dialog, asks);
        self.toast(c);
    }

    /// Linksonder: wat er nu speelt.
    fn draw_inset(&mut self, c: &mut Canvas) {
        let x = &mut self.x;
        let on = self.inset;
        let q = if on { r(91.0, 546.0, 126.0, 125.0) } else { r(43.0, 565.0, 106.0, 106.0) };
        if on {
            c.glow(r(230.0, 540.0, 520.0, 130.0), 10.0, 60.0, al(hex(0x0E3767), 0.95));
            c.glow(q.grow(3.0), 5.0, 11.0, al(hex(0x8FD4FF), 0.4));
        }
        let (title, sub, art) = match (&x.film, x.speler.current()) {
            (Some(f), _) => (f.title.clone(), f.sub.clone(), None),
            (_, Some(t)) => (t.title.clone(), t.artist.clone(), t.art.clone()),
            _ => return,
        };
        if let Some(f) = &x.film {
            c.rect(q, 0.0, hex(0x000000));
            f.draw(c, f.fit(q), 1.0);
        } else {
            tile(c, x, art.as_deref(), false, q, "note", 0.0);
        }
        if on {
            c.stroke(q.grow(4.5), 5.0, 2.4, hex(0xE6F0F7), hex(0xA9C4D8));
            c.text_fit(&title, 258.0, 573.0, 480.0, 25.0, W::Semibold, WHITE);
            c.text_fit(&sub, 258.0, 603.0, 480.0, 21.5, W::Regular, hex(0x9BD0F5));
        }
        x.hot(c, q, Hit(CHROME, INSET));
    }

    fn chrome(&mut self, c: &mut Canvas, start: bool, dialog: bool) {
        let deep = self.stack.len() > 1;
        let x = &mut self.x;
        let awake = x.time - x.mouse_seen < 3.0;
        self.bar.to = if awake { 1.0 } else { 0.0 };
        let a = self.bar.step(x, 9.0);
        let dx = c.w - 1280.0;
        if a < 0.99 && start {
            c.push();
            c.alpha(1.0 - a);
            c.text(&hm(now()), 1192.0 + dx, 44.0, 22.0, W::Regular, WHITE, Align::R);
            button_orb(c, x, 1218.8 + dx, 43.0, 17.0, true);
            c.pop();
        }
        if a < 0.01 {
            return;
        }
        let playing = x.film.as_ref().map(|f| !f.p.paused()).unwrap_or(x.speler.playing());
        let any = x.film.is_some() || x.speler.active();
        c.push();
        c.alpha(a);
        c.glow(r(980.0 + dx, 712.0, 320.0, 30.0), 10.0, 70.0, al(hex(0x2F8FD0), 0.55));
        let hot = |i: usize, h: Option<Hit>| h == Some(Hit(CHROME, i));
        // Terug en de groene knop.
        back_button(c, deep && !dialog);
        x.hot(c, r(12.0, 8.0, 38.0, 38.0), Hit(CHROME, BACK));
        button_orb(c, x, 77.0, 27.2, if hot(HOME, self.hover) { 19.8 } else { 18.6 }, !dialog);
        x.hot(c, r(57.0, 7.0, 40.0, 40.0), Hit(CHROME, HOME));
        for (i, (px, ic)) in [(1182.0, "min"), (1218.0, if x.fullscreen { "window" } else { "max" }), (1254.0, "close")].into_iter().enumerate() {
            let on = hot(2 + i, self.hover);
            c.icon(ic, px + dx, 22.0, 13.0, al(WHITE, if on { 1.0 } else { 0.8 }));
            x.hot(c, r(px + dx - 17.0, 6.0, 34.0, 32.0), Hit(CHROME, 2 + i));
        }
        for px in [906.0, 949.0, 1153.0] {
            c.rect(r(px + dx, 683.0, 1.4, 18.0), 0.0, al(WHITE, 0.55));
        }
        for (i, (px, ic)) in BAR.iter().enumerate().filter(|b| b.1.0 > 0.0) {
            let (px, on) = (px + dx, hot(10 + i, self.hover));
            if i == 7 {
                let q = r(px - 18.0, 674.0, 36.0, 36.0);
                let (t, b) = if any { (hex(0xB5DCF7), hex(0x1C5FA3)) } else { (hex(0xC9CED4), hex(0x5C6670)) };
                c.glow(q, 18.0, 8.0, al(t, if on { 0.7 } else { 0.35 }));
                c.grad_v(q, 18.0, t, b);
                c.stroke(q, 18.0, 1.2, al(WHITE, 0.8), al(WHITE, 0.3));
                c.icon(if playing { "pause" } else { "play" }, px + if playing { 0.0 } else { 1.0 }, 692.0, 19.0, WHITE);
            } else {
                let ic = if *ic == "vol" && x.audio.muted.load(Relaxed) { "mute" } else { *ic };
                let col = if i == 0 && x.film.as_ref().is_some_and(|f| f.p.recording()) { hex(0xE5392E) } else { al(WHITE, if on { 1.0 } else { 0.78 }) };
                c.icon(ic, px, 692.0, if i == 0 { 14.0 } else { 16.0 }, col);
            }
            x.hot(c, r(px - 18.0, 674.0, 36.0, 36.0), Hit(CHROME, 10 + i));
        }
        c.pop();
    }
    fn toast(&mut self, c: &mut Canvas) {
        let x = &mut self.x;
        let Some((s, t)) = &x.toast else { return };
        let age = x.time - t;
        // Een lange melding krijgt meer regels en blijft langer staan.
        let mut lines = vec![String::new()];
        for w in s.split(' ') {
            let l = lines.last_mut().unwrap();
            let new = if l.is_empty() { w.to_string() } else { format!("{l} {w}") };
            if !l.is_empty() && lines.len() < 3 && c.width(&new, 22.0, W::Semibold) > 760.0 { lines.push(w.into()) } else { *lines.last_mut().unwrap() = new }
        }
        let stay = if lines.len() > 1 { 9.0 } else { 4.0 };
        if age > stay {
            x.toast = None;
            return;
        }
        let a = (age / 0.2).min(1.0).min((stay - age) / 0.4);
        let w = lines.iter().map(|l| c.width(l, 22.0, W::Semibold)).fold(0.0, f32::max).min(c.w - 160.0) + 48.0;
        let h = 22.0 + 30.0 * lines.len() as f32;
        let q = r(c.w / 2.0 - w / 2.0, 658.0 - h, w, h);
        c.push();
        c.alpha(a);
        c.glow(q, 4.0, 18.0, al(hex(0x000A20), 0.5));
        c.grad4(q, 4.0, [hex(0x4A86AA), hex(0x174672), hex(0x2C6690), hex(0x153F67)]);
        c.stroke(q, 4.0, 1.8, al(hex(0xA9C9DC), 0.8), al(hex(0x7FA6C0), 0.6));
        for (i, l) in lines.iter().enumerate() {
            c.text_fit(l, q.x + 24.0, q.y + 26.0 + 30.0 * i as f32, w - 46.0, 22.0, W::Semibold, WHITE);
        }
        c.pop();
        x.moving = true;
    }

    // ---- invoer ----
    pub fn key(&mut self, k: Key) {
        match k {
            Key::Play => self.toggle(),
            Key::Stop => self.stop(),
            Key::Home => {
                self.x.audio.blip(Blip::Back);
                self.x.todo.push(Cmd::Home);
            }
            _ if self.inset => match k {
                Key::Enter => self.open_playing(),
                Key::Up | Key::Right | Key::Back => self.inset = false,
                _ => {}
            },
            _ => {
                let used = self.stack.last_mut().is_some_and(|p| p.0.key(k, &mut self.x));
                match k {
                    _ if used => {}
                    Key::Down if self.shows_inset() => self.inset = true,
                    Key::Next => self.skip(1),
                    Key::Prev => self.skip(-1),
                    Key::Back if self.stack.len() > 1 => {
                        if store::flag("geluidjes", true) {
                            self.x.audio.blip(Blip::Back);
                        }
                        self.x.back();
                    }
                    _ => {}
                }
            }
        }
        self.run();
    }
    fn open_playing(&mut self) {
        if self.x.film.is_some() { self.x.push(film::FilmPage::new()) } else { self.x.push(crate::now::Now::new()) }
    }
    fn toggle(&mut self) {
        match &self.x.film {
            Some(f) => f.p.pause(!f.p.paused()),
            None => self.x.speler.toggle(),
        }
    }
    fn stop(&mut self) {
        self.x.film = None;
        self.x.speler.stop();
    }
    fn skip(&mut self, d: i32) {
        if self.x.film.is_none() {
            if d > 0 { self.x.speler.next() } else { self.x.speler.prev() }
        } else if let Some(p) = self.stack.iter_mut().rev().find(|p| p.0.is_film()) {
            p.0.key(if d > 0 { Key::Right } else { Key::Left }, &mut self.x);
        }
    }
    fn at(&self) -> Option<Hit> {
        let (mx, my) = self.x.mouse;
        self.x.hots.iter().rev().find(|h| h.0.has(mx, my)).map(|h| h.1)
    }
    pub fn mouse(&mut self, mx: f32, my: f32) {
        self.x.mouse = (mx, my);
        self.x.mouse_seen = self.x.time;
        let h = self.at();
        if h != self.hover {
            self.hover = h;
            if let (Some(h), Some(p)) = (h.filter(|h| h.0 != CHROME), self.stack.last_mut()) {
                self.inset = false;
                p.0.hover(h, &mut self.x);
            }
        }
    }
    /// Geeft terug of er niets onder de muis zat (dan mag je het venster verslepen).
    pub fn click(&mut self) -> bool {
        self.x.mouse_seen = self.x.time;
        let Some(h) = self.at() else {
            if let Some(p) = self.stack.last_mut().filter(|p| p.0.bare()) {
                p.0.click(Hit(0, 0), &mut self.x);
            }
            self.run();
            return true;
        };
        if h.0 != CHROME {
            if let Some(p) = self.stack.last_mut() {
                p.0.click(h, &mut self.x);
            }
            self.run();
            return false;
        }
        let v = self.x.audio.volume();
        match h.1 {
            BACK => self.key(Key::Back),
            HOME => self.key(Key::Home),
            2 => self.want.push(Want::Minimize),
            3 => self.want.push(Want::Fullscreen),
            4 => crate::forms::quit(&mut self.x),
            10 => film::record(&mut self.x),
            11 => crate::guide::open(&mut self.x),
            12 | 13 => {
                let k = if h.1 == 13 { Key::PageUp } else { Key::PageDown };
                if let Some(p) = self.stack.iter_mut().rev().find(|p| p.0.is_film()) {
                    p.0.key(k, &mut self.x);
                }
            }
            14 => self.stop(),
            15 | 19 => {
                let d = if h.1 == 19 { 30.0 } else { -10.0 };
                match &self.x.film {
                    Some(f) => f.p.seek((f.p.pos() + d).max(0.0)),
                    None => {
                        let t = self.x.speler.pos() + d;
                        self.x.speler.seek(t.max(0.0))
                    }
                }
            }
            16 => self.skip(-1),
            17 => self.toggle(),
            18 => self.skip(1),
            20 => self.mute(),
            21 => self.volume(v - 0.05),
            22 => self.volume(v + 0.05),
            INSET => self.open_playing(),
            _ => {}
        }
        self.run();
        false
    }
    pub fn mute(&mut self) {
        let m = !self.x.audio.muted.load(Relaxed);
        self.x.audio.muted.store(m, Relaxed);
        self.x.say(if m { "Geluid uit" } else { "Geluid aan" });
    }
    pub fn volume(&mut self, v: f32) {
        self.x.audio.set_volume(v);
        let v = self.x.audio.volume();
        store::set("volume", serde_json::json!(v));
        self.x.say(format!("Volume {}%", (v * 100.0).round()));
    }
    pub fn wheel(&mut self, d: i32) {
        self.x.mouse_seen = self.x.time;
        if let Some(p) = self.stack.last_mut() {
            p.0.wheel(d, &mut self.x);
        }
        self.run();
    }
}
