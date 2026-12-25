//! Menu Start: de rijen glijden op en neer achter een vaste tegel langs.

use crate::bieb;
use crate::film;
use crate::gfx::*;
use crate::pages;
use crate::store;
use crate::text::W;
use crate::ui::*;

#[derive(Clone, Copy, PartialEq)]
enum Art {
    Extras,
    Covers,
    Photos,
    Videos,
    Posters,
    Shows,
    Channels,
    Records,
    Icon(&'static str),
    Settings,
    Stars,
    Now,
}
struct It {
    label: String,
    icon: &'static str,
    art: Art,
    act: Do,
}
struct Row {
    name: &'static str,
    items: Vec<It>,
}

pub struct Start {
    rows: Vec<Row>,
    row: usize,
    col: Vec<usize>,
    y: An,
    xs: Vec<An>,
    press: f32,
    fire: Option<Do>,
    had: (bool, bool),
}

fn it(label: &str, icon: &'static str, art: Art, f: impl Fn(&mut Ctx) + 'static) -> It {
    It { label: label.into(), icon, art, act: act(f) }
}

fn rows(music: Option<(String, bool)>) -> Vec<Row> {
    let mut v = vec![
        Row { name: "Extra's", items: vec![it("extra's", "gear", Art::Extras, |x| x.push(pages::extras()))] },
        Row {
            name: "Afbeeldingen en video's",
            items: vec![
                it("afbeeldingenbibliotheek", "photo", Art::Photos, |x| x.push(pages::pictures())),
                it("favorieten afspelen", "star", Art::Stars, |x| pages::play_pictures(x)),
                it("video's", "tiles", Art::Videos, |x| x.push(pages::videos())),
            ],
        },
        Row {
            name: "Muziek",
            items: vec![
                it("muziek", "note", Art::Covers, |x| x.push(pages::music())),
                it("favorieten afspelen", "star", Art::Stars, |x| pages::play_favorites(x)),
                it("radio", "radio", Art::Icon("radio"), |x| x.push(pages::radio())),
                it("zoeken", "search", Art::Icon("search"), |x| x.push(crate::forms::Search::new())),
            ],
        },
        Row {
            name: "Films",
            items: vec![
                it("films", "film", Art::Posters, |x| x.push(pages::movies())),
                it("dvd afspelen", "disc", Art::Icon("disc"), |x| {
                    x.push(crate::panel::Dialog::new("Dvd afspelen", "Kies een film of video op deze computer of op een aangesloten schijf.", vec![("Bestand kiezen", act(film::pick)), ("Annuleren", act(|_| ()))], 0))
                }),
                it("series", "list", Art::Shows, |x| x.push(pages::shows())),
            ],
        },
        Row {
            name: "Tv",
            items: vec![
                it("tv-opnamen", "radio", Art::Records, |x| x.push(pages::recordings())),
                if crate::iptv::profile().is_some() { it("live-tv", "tv", Art::Channels, |x| film::live(x)) } else { it("live-tv instellen", "gear", Art::Channels, |x| film::live(x)) },
                it("gids", "guide", Art::Icon("guide"), |x| crate::guide::open(x)),
                it("zenders", "tiles", Art::Channels, |x| x.push(pages::channels())),
            ],
        },
        Row {
            name: "Taken",
            items: vec![
                it("afsluiten", "power", Art::Icon("power"), |x| crate::forms::quit(x)),
                it("instellingen", "gear", Art::Settings, |x| x.push(crate::forms::settings())),
                it("synchroniseren", "sync", Art::Icon("sync"), |x| {
                    refresh();
                    x.say("Alle bibliotheken worden bijgewerkt");
                }),
                it("extender", "tv", Art::Icon("tv"), |x| {
                    x.push(crate::panel::Dialog::new("Geen extender gevonden", "Mediacentrum kan geen verbinding maken met een Extender, zoals een Xbox 360. Microsoft ondersteunt dit niet meer.", vec![("OK", act(|_| ()))], 0))
                }),
                it("alleen media", "alone", Art::Icon("alone"), |x| x.todo.push(Cmd::Fullscreen)),
            ],
        },
    ];
    if let Some((t, film)) = music {
        let i = v.iter().position(|r| r.name == if film { "Tv" } else { "Muziek" }).unwrap_or(0);
        v.insert(i + 1, Row { name: "Nu afspelen", items: vec![It { label: t, icon: "play", art: Art::Now, act: act(move |x| if film { x.push(film::FilmPage::new()) } else { x.push(crate::now::Now::new()) }) }] });
    }
    v
}

pub fn refresh() {
    bieb::scan();
    crate::iptv::load(true);
    crate::jotta::load(true);
    crate::spotify::send(crate::spotify::Cmd::Refresh(true));
    crate::radio::load();
}

impl Start {
    pub fn new() -> Start {
        let rows = rows(None);
        let mut s = Start { row: 2, col: rows.iter().map(|_| 0).collect(), y: An::at(2.0), xs: rows.iter().map(|_| An::at(0.0)).collect(), rows, press: -1.0, fire: None, had: (false, crate::iptv::profile().is_some()) };
        for (name, c) in [("Taken", 1), ("Tv", 1)] {
            if let Some(i) = s.rows.iter().position(|r| r.name == name) {
                s.col[i] = c;
                s.xs[i] = An::at(c as f32);
            }
        }
        s
    }
    /// "Nu afspelen" komt erbij zodra er iets speelt, zonder dat de keuze verspringt.
    fn sync(&mut self, x: &Ctx) {
        let film = x.film.as_ref().map(|f| f.title.clone());
        let on = film.clone().map(|t| (t, true)).or_else(|| x.speler.current().map(|t| (t.title.clone(), false)));
        let had = (on.is_some(), crate::iptv::profile().is_some());
        if had == self.had {
            if let Some((t, _)) = &on {
                if let Some(r) = self.rows.iter_mut().find(|r| r.name == "Nu afspelen") {
                    r.items[0].label = t.clone();
                }
            }
            return;
        }
        self.had = had;
        let old: Vec<(&str, usize)> = self.rows.iter().map(|r| r.name).zip(self.col.iter().copied()).collect();
        let name = self.rows[self.row].name;
        self.rows = rows(on);
        self.col = self.rows.iter().map(|r| old.iter().find(|o| o.0 == r.name).map(|o| o.1.min(r.items.len() - 1)).unwrap_or(0)).collect();
        self.xs = self.col.iter().map(|c| An::at(*c as f32)).collect();
        self.row = self.rows.iter().position(|r| r.name == name).unwrap_or(2);
        self.y = An::at(self.row as f32);
    }
}

/// Hoogte van een rijnaam op `d` rijen onder de gekozen rij.
fn row_y(d: f32) -> f32 {
    if d <= -1.0 {
        313.0 + (d + 1.0) * 65.5
    } else if d <= 0.0 {
        400.0 + d * 87.0
    } else {
        400.0 + d * 272.0
    }
}

impl Page for Start {
    fn draw(&mut self, c: &mut Canvas, x: &mut Ctx, age: f32) {
        self.sync(x);
        self.y.to = self.row as f32;
        let y = self.y.step(x, 13.0);
        let a = ease(age, 0.05, 0.35);
        c.push();
        c.alpha(a);
        c.zoom(0.92 + 0.08 * a, 335.0, 400.0);

        // Rijnamen, vervagend naar boven en onder.
        c.push();
        c.clip(r(0.0, 78.0, c.w, 614.0), [0.0, 74.0, 0.0, 62.0]);
        for (i, row) in self.rows.iter().enumerate() {
            let d = i as f32 - y;
            if !(-6.0..1.6).contains(&d) {
                continue;
            }
            let near = (1.0 - d.abs()).clamp(0.0, 1.0);
            let hot = x.live && x.hots.is_empty() && false;
            let col = mix(al(hex(0x7FB2DE), if hot { 0.9 } else { 0.52 }), WHITE, near * near);
            let w = c.text(row.name, 230.0 - 19.0 * near, row_y(d), 54.0 + 4.0 * near, W::Light, col, Align::L);
            x.hot(c, r(200.0, row_y(d) - 32.0, w + 60.0, 64.0), Hit(1, i));
        }
        c.pop();

        // De andere keuzes op deze rij, als vage pictogrammen.
        let row = self.row;
        let settle = 1.0 - ((y - row as f32).abs() * 2.2).min(1.0);
        self.xs[row].to = self.col[row] as f32;
        let cx = self.xs[row].step(x, 14.0);
        c.push();
        c.alpha(settle);
        for (i, item) in self.rows[row].items.iter().enumerate() {
            let d = i as f32 - cx;
            if d.abs() < 0.02 {
                continue;
            }
            // De eerste buur staat verder weg dan de rest: de tegel is breder.
            let off = d.signum() * (d.abs().min(1.0) * 231.0 + (d.abs() - 1.0).max(0.0) * 185.5);
            let px = 335.0 + off;
            let k = ((d.abs() - 0.35) / 0.65).clamp(0.0, 1.0) * 0.62;
            c.icon(item.icon, px, 501.0, 46.0, al(hex(0x86B9E2), k));
            let tw = c.width(&item.label, 20.5, W::Regular);
            if tw > 148.0 {
                c.text_fit(&item.label, px - 74.0, 559.0, 146.0, 20.5, W::Regular, al(hex(0x86B9E2), k));
            } else {
                c.text(&item.label, px, 559.0, 20.5, W::Regular, al(hex(0x86B9E2), k), Align::C);
            }
            x.hot(c, r(px - 80.0, 465.0, 160.0, 115.0), Hit(2, i));
        }
        c.pop();

        // De tegel zelf blijft staan; de inhoud schuift erdoorheen.
        let p = if self.press >= 0.0 {
            self.press += x.dt;
            x.moving = true;
            1.0 - 0.10 * (self.press / 0.09).min(1.0)
        } else {
            1.0
        };
        let q = r(215.5, 437.0, 239.0, 132.5);
        x.hot(c, q.grow(4.0), Hit(3, 0));
        c.push();
        c.zoom(p, q.cx(), q.cy());
        frame(c, q);
        c.push();
        c.clip(q.grow(-1.5), [0.0; 4]);
        let lo = (y.floor().max(0.0)) as usize;
        for i in lo..(lo + 2).min(self.rows.len()) {
            let dy = (i as f32 - y) * 210.0;
            let cx = if i == row { cx } else { self.col[i] as f32 };
            for (j, item) in self.rows[i].items.iter().enumerate() {
                let dx = (j as f32 - cx) * q.w * 1.12;
                if dx.abs() < q.w && dy.abs() < q.h * 1.5 {
                    c.push();
                    c.shift(dx, dy);
                    draw_art(c, x, item.art, q);
                    c.pop();
                }
            }
        }
        c.pop();
        // Glans over het glas.
        c.push();
        c.clip(r(q.x, q.y, q.w, q.h), [0.0, 0.0, 0.0, 0.0]);
        c.grad4(r(q.x, q.y, q.w, 46.0), 2.0, [al(WHITE, 0.34), al(WHITE, 0.10), al(WHITE, 0.0), al(WHITE, 0.0)]);
        c.pop();
        c.stroke(q, 2.0, 1.6, al(hex(0xCFE0EE), 0.8), al(hex(0x7CA0BF), 0.55));
        c.pop();

        // Het onderschrift schuift mee.
        c.push();
        c.clip(r(q.x - 2.0, 574.0, q.w + 4.0, 74.0), [0.0; 4]);
        for i in lo..(lo + 2).min(self.rows.len()) {
            let dy = (i as f32 - y) * 150.0;
            let cx = if i == row { cx } else { self.col[i] as f32 };
            for (j, item) in self.rows[i].items.iter().enumerate() {
                let dx = (j as f32 - cx) * q.w * 1.12;
                if dx.abs() < q.w * 1.1 && dy.abs() < 90.0 {
                    let mut lines = c.wrap(&item.label, 28.0, W::Semilight, 226.0);
                    if item.art == Art::Now {
                        lines = vec![];
                        c.push();
                        c.clip(r(q.x + dx, 570.0, q.w - 8.0, 80.0), [0.0, 0.0, 16.0, 0.0]);
                        let w = c.width(&item.label, 27.0, W::Semilight);
                        let sub = x.film.as_ref().map(|f| f.sub.clone()).or_else(|| x.speler.current().map(|t| t.artist.clone())).unwrap_or_default();
                        c.text(&item.label, if w > 224.0 { 222.0 + dx } else { 444.0 - w + dx }, 592.0 + dy, 27.0, W::Semilight, WHITE, Align::L);
                        let w = c.width(&sub, 20.0, W::Regular);
                        c.text(&sub, if w > 224.0 { 222.0 + dx } else { 444.0 - w + dx }, 622.0 + dy, 20.0, W::Regular, al(PALE, 0.8), Align::L);
                        c.pop();
                    }
                    for (n, l) in lines.iter().take(2).enumerate() {
                        c.text(l, 444.0 + dx, 592.0 + n as f32 * 33.0 + dy, 28.0, W::Semilight, WHITE, Align::R);
                    }
                }
            }
        }
        c.pop();
        c.pop();
        if self.press > 0.13 {
            self.press = -1.0;
            if let Some(f) = self.fire.take() {
                f(x);
            }
        }
    }

    fn key(&mut self, k: Key, x: &mut Ctx) -> bool {
        let n = self.rows.len();
        let m = self.rows[self.row].items.len();
        let col = &mut self.col[self.row];
        let old = (self.row, *col);
        match k {
            Key::Up => self.row = self.row.saturating_sub(1),
            Key::Down => self.row = (self.row + 1).min(n - 1),
            Key::Left => *col = col.saturating_sub(1),
            Key::Right => *col = (*col + 1).min(m - 1),
            Key::PageUp => self.row = 0,
            Key::PageDown => self.row = n - 1,
            Key::Enter => {
                if self.press < 0.0 {
                    x.tock();
                    self.press = 0.0;
                    self.fire = Some(self.rows[self.row].items[*col].act.clone());
                }
                return true;
            }
            _ => return false,
        }
        if old != (self.row, self.col[self.row]) {
            x.tick();
        }
        true
    }
    fn click(&mut self, h: Hit, x: &mut Ctx) {
        match h {
            Hit(1, i) if i != self.row => {
                self.row = i;
                x.tick();
            }
            Hit(2, i) => {
                self.col[self.row] = i;
                x.tick();
            }
            Hit(3, _) | Hit(1, _) => {
                self.key(Key::Enter, x);
            }
            _ => {}
        }
    }
    fn wall(&self) -> u8 {
        1
    }
}

fn frame(c: &mut Canvas, q: R) {
    c.push();
    c.shift(5.0, 6.0);
    c.glow(q, 2.0, 16.0, al(hex(0x000A20), 0.55));
    c.pop();
    c.grad4(q, 2.0, [al(hex(0x5B7BA6), 0.75), al(hex(0x2A4F7E), 0.75), al(hex(0x062C5E), 0.85), al(hex(0x12427A), 0.75)]);
}

/// Rooster van plaatjes dat links en rechts vervaagt, zoals op de tegels van het origineel.
fn collage(c: &mut Canvas, x: &mut Ctx, q: R, keys: &[String], (cols, rows): (usize, usize), aspect: f32, spare: &[(&'static str, u32)]) {
    let ch = (q.h - 20.0) / rows as f32;
    let cw = ch * aspect;
    let x0 = q.cx() - cw * cols as f32 / 2.0;
    c.push();
    c.clip(r(q.x + 6.0, q.y, q.w - 12.0, q.h), [44.0, 0.0, 44.0, 0.0]);
    for i in 0..cols * rows {
        let (cx, cy) = (i % cols, i / cols);
        let t = r(x0 + cx as f32 * cw + 1.0, q.y + 10.0 + cy as f32 * ch + 1.0, cw - 2.0, ch - 2.0);
        if keys.is_empty() {
            let (ic, col) = spare[i * 7 % spare.len()];
            let k = hex(col);
            c.grad_v(t, 2.0, mix(k, WHITE, 0.35), k);
            c.icon(ic, t.cx(), t.cy(), ch * 0.58, al(WHITE, 0.9));
        } else {
            tile(c, x, Some(&keys[(i * 5 + cy) % keys.len()]), false, t, "", 0.0);
        }
    }
    c.pop();
}

const COLORS: [(&str, u32); 8] = [("note", 0xC8402F), ("star", 0xD9A520), ("wave", 0x2F8FB5), ("disc", 0x7A4C9E), ("sun", 0x3E9A63), ("vol", 0xB8433A), ("radio", 0x2D6FA8), ("play", 0xD07A2B)];

fn sample(kind: Art) -> Vec<String> {
    thread_local!(static C: std::cell::RefCell<(u64, Vec<(u8, Vec<String>)>)> = Default::default());
    let id = match kind {
        Art::Covers => 0,
        Art::Photos => 1,
        Art::Videos => 2,
        Art::Posters => 3,
        Art::Shows => 4,
        Art::Records => 5,
        _ => 6,
    };
    C.with(|c| {
        let mut c = c.borrow_mut();
        if c.0 != bieb::rev() {
            *c = (bieb::rev(), vec![]);
        }
        if let Some(v) = c.1.iter().find(|v| v.0 == id) {
            return v.1.clone();
        }
        let thin = |l: Vec<String>| {
            let n = l.len().div_ceil(24).max(1);
            l.into_iter().step_by(n).take(24).collect::<Vec<_>>()
        };
        let v = bieb::read(|b| match kind {
            Art::Covers => {
                let mut s = std::collections::BTreeSet::new();
                b.local.iter().chain(&b.spotify).filter_map(|t| t.art.clone().filter(|_| s.insert(t.album.clone()))).collect()
            }
            Art::Photos => b.folders.iter().chain(&b.cloud).flat_map(|f| f.items.iter().filter(|i| !i.video).take(8)).map(|i| i.key.clone()).collect(),
            Art::Videos => b.videos.iter().take(60).map(|v| v.key.clone()).collect(),
            Art::Posters => b.catalog.movies.iter().rev().take(400).filter_map(|m| m.poster.clone()).collect(),
            Art::Shows => b.catalog.shows.iter().rev().take(400).filter_map(|m| m.poster.clone()).collect(),
            Art::Records => b.recordings.iter().map(|r| r.path.clone()).collect(),
            _ => vec![],
        });
        let v = thin(v);
        c.1.push((id, v.clone()));
        v
    })
}

fn draw_art(c: &mut Canvas, x: &mut Ctx, a: Art, q: R) {
    match a {
        Art::Extras => collage(c, x, q, &[], (6, 3), 1.0, &[("sun", 0xE3B62B), ("cloud", 0x2F8FC4), ("note", 0x46A35A), ("clock", 0x8A8F98), ("wave", 0x7D3F98), ("tv", 0x1F9CA8), ("photo", 0xC24A7B), ("star", 0xCE4B32), ("radio", 0x3A5FA8), ("film", 0xD7772A), ("rain", 0x5B7FB8)]),
        Art::Covers => collage(c, x, q, &sample(a), (6, 3), 1.0, &COLORS),
        Art::Photos => collage(c, x, q, &sample(a), (5, 3), 1.25, &[("photo", 0x3C8D5A), ("sun", 0xD08A2A), ("photo", 0x3673A8), ("star", 0xB5443A), ("photo", 0x6C4A9A)]),
        Art::Videos => collage(c, x, q, &sample(a), (4, 3), 1.6, &[("film", 0x4C9A3E), ("play", 0x2F7FB5), ("film", 0xC97A2C), ("tv", 0x1E8C8C)]),
        Art::Posters | Art::Shows => collage(c, x, q, &sample(a), (5, 2), 0.72, &[("film", 0x9C3A34), ("play", 0x2B5F96), ("star", 0xB98A28), ("film", 0x43784A), ("tv", 0x5E4B8B)]),
        Art::Records => collage(c, x, q, &sample(a), (3, 1), 1.0, &[("tv", 0x2D6B9A), ("film", 0x4C8A58), ("rec", 0xA83A3A)]),
        Art::Channels => {
            // Testbeeld op een toestelletje, met een tandwiel ernaast.
            let t = r(q.x + 24.0, q.y + 27.0, 106.0, 76.0);
            c.rect(t.grow(4.0), 5.0, hex(0x20252C));
            for (i, k) in [0xD8D8D8, 0xE2D53A, 0x35C6D4, 0x3DBE4C, 0xD944C2, 0xD8392F, 0x3049C8].iter().enumerate() {
                c.rect(r(t.x + i as f32 * t.w / 7.0, t.y, t.w / 7.0 + 0.5, t.h * 0.72), 0.0, hex(*k));
            }
            c.grad4(r(t.x, t.y + t.h * 0.72, t.w, t.h * 0.28), 0.0, [hex(0x101010), hex(0xF0F0F0), hex(0x101010), hex(0xF0F0F0)]);
            c.icon(if crate::iptv::profile().is_some() { "play" } else { "gear" }, q.x + 181.0, q.cy(), 52.0, hex(0xE4ECF3));
        }
        Art::Settings => {
            for (dx, ic, on) in [(-61.0, "plus", false), (0.0, "check", true), (60.0, "minus", false)] {
                let s = if on { 26.0 } else { 23.0 };
                let b = r(q.cx() + dx - s, q.cy() - s, 2.0 * s, 2.0 * s);
                if on {
                    c.grad_v(b, 4.0, hex(0x46719B), hex(0x0A2B52));
                    c.stroke(b, 4.0, 2.0, hex(0xD8E6F0), hex(0x90AFC8));
                } else {
                    c.stroke(b, 4.0, 1.5, al(hex(0x86AACB), 0.45), al(hex(0x86AACB), 0.35));
                }
                c.icon(ic, b.cx(), b.cy(), if on { 34.0 } else { 20.0 }, al(WHITE, if on { 0.95 } else { 0.3 }));
            }
        }
        Art::Stars => {
            for (dx, dy, s, a) in [(-46.0, 4.0, 62.0, 0.95), (18.0, -14.0, 44.0, 0.8), (56.0, 14.0, 34.0, 0.65), (76.0, -24.0, 22.0, 0.5)] {
                c.icon("star", q.cx() + dx, q.cy() + dy + 2.0, s * 1.12, al(hex(0x7A5A10), 0.5 * a));
                c.icon("star", q.cx() + dx, q.cy() + dy, s, al(hex(0xF4DC7A), a));
            }
        }
        Art::Now => {
            if let Some(f) = &x.film {
                let k = f.fit(r(q.x + 10.0, q.y + 6.0, q.w - 20.0, q.h - 12.0));
                f.draw(c, k, 1.0);
            } else if let Some(t) = x.speler.current().cloned() {
                tile(c, x, t.art.as_deref(), false, r(q.cx() - 62.0, q.cy() - 62.0, 124.0, 124.0), "note", 0.0);
            }
        }
        Art::Icon(i) => {
            c.glow(r(q.cx() - 26.0, q.cy() - 26.0, 52.0, 52.0), 26.0, 40.0, al(hex(0x6FC4F5), 0.25));
            c.icon(i, q.cx() + 1.0, q.cy() + 3.0, 78.0, al(hex(0x021633), 0.5));
            c.icon(i, q.cx(), q.cy(), 78.0, al(hex(0xE2EEF7), 0.95));
        }
    }
    let _ = store::flag;
}
