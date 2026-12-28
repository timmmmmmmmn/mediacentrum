//! Instellingen, inloggen, zoeken en het weer.

use crate::bieb;
use crate::gfx::*;
use crate::lijst::Item;
use crate::panel::Dialog;
use crate::text::W;
use crate::ui::*;
use crate::{iptv, net, pages, store};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Slot<V> = Arc<Mutex<Option<V>>>;

// ---- lijst met keuzes ----
type Rows = Box<dyn Fn() -> Vec<(String, String, Do)>>;
/// Een lijst zoals "instellingen > algemeen"; de regels worden steeds opnieuw opgevraagd.
pub struct Menu {
    head: &'static str,
    rows: Rows,
    note: Box<dyn Fn() -> String>,
    sel: usize,
    top: An,
}
fn menu(head: &'static str, rows: impl Fn() -> Vec<(String, String, Do)> + 'static) -> Menu {
    Menu { head, rows: Box::new(rows), note: Box::new(String::new), sel: 0, top: An::default() }
}
impl Menu {
    fn note(mut self, f: impl Fn() -> String + 'static) -> Menu {
        self.note = Box::new(f);
        self
    }
}
fn go(n: &str, f: impl Fn(&mut Ctx) + 'static) -> (String, String, Do) {
    (n.into(), String::new(), act(f))
}
impl Page for Menu {
    fn draw(&mut self, c: &mut Canvas, x: &mut Ctx, age: f32) {
        if age < 0.6 {
            x.moving = true;
        }
        left_title(c, "instellingen", age);
        let rows = (self.rows)();
        self.sel = self.sel.min(rows.len().saturating_sub(1));
        c.push();
        c.alpha(ease(age, 0.08, 0.3));
        c.shift((1.0 - ease(age, 0.08, 0.35)) * 50.0, 0.0);
        c.text(self.head, 476.0, 59.0, 28.0, W::Semibold, WHITE, Align::L);
        let mut y0 = 176.0f32;
        let note = (self.note)();
        if !note.is_empty() {
            let n = c.para(&note, 476.0, 118.0, 550.0, 22.0, 28.0, W::Regular, hex(0x9BD0F5), 7);
            y0 = y0.max(118.0 + n as f32 * 28.0 + 26.0);
        }
        self.top.to = (self.sel as f32 - 7.0).max(0.0);
        let top = self.top.step(x, 13.0);
        c.push();
        c.clip(r(460.0, y0 - 26.0, 590.0, 690.0 - y0), [0.0; 4]);
        for (i, (name, right, _)) in rows.iter().enumerate() {
            let y = y0 + (i as f32 - top) * 50.6;
            let q = r(476.0, y - 23.0, 550.0, 46.0);
            let on = i == self.sel && x.live;
            if on {
                glass(c, q, 1.0);
            }
            let rw = c.width(right, 20.0, W::Regular).min(230.0);
            c.text_fit(name, 490.0, y, 520.0 - rw, 25.0, W::Semibold, if on { WHITE } else { hex(0xA9D9F7) });
            if rw > 0.0 {
                c.text_fit(right, 1012.0 - rw, y, rw + 2.0, 20.0, W::Regular, hex(0x9BD0F5));
            }
            x.hot(c, q, Hit(71, i));
        }
        c.pop();
        c.pop();
    }
    fn key(&mut self, k: Key, x: &mut Ctx) -> bool {
        let rows = (self.rows)();
        match k {
            Key::Up if self.sel > 0 => self.sel -= 1,
            Key::Down if self.sel + 1 < rows.len() => self.sel += 1,
            Key::Enter => {
                if let Some(r) = rows.get(self.sel) {
                    x.tock();
                    (r.2)(x);
                }
                return true;
            }
            _ => return false,
        }
        x.tick();
        true
    }
    fn hover(&mut self, h: Hit, x: &mut Ctx) {
        if h.0 == 71 && self.sel != h.1 {
            self.sel = h.1;
            x.tick();
        }
    }
    fn click(&mut self, h: Hit, x: &mut Ctx) {
        if h.0 == 71 {
            self.sel = h.1;
            self.key(Key::Enter, x);
        }
    }
}

// ---- formulier ----
enum Row {
    Text(String),
    Check(&'static str, &'static str, bool),
    Pick(&'static str, &'static str, Vec<(String, Value)>, usize),
    Field(&'static str, String, bool),
}
type Job = Arc<dyn Fn(Vec<String>) -> Result<(), String> + Send + Sync>;
pub struct Form {
    head: &'static str,
    ok: &'static str,
    rows: Vec<Row>,
    job: Option<Job>,
    after: Do,
    wait: Option<Slot<Result<(), String>>>,
    error: Option<String>,
    sel: usize,
    side: Option<usize>,
}
impl Form {
    fn new(head: &'static str, ok: &'static str, rows: Vec<Row>) -> Form {
        let sel = rows.iter().position(|r| !matches!(r, Row::Text(_))).unwrap_or(0);
        Form { head, ok, rows, job: None, after: act(|_| ()), wait: None, error: None, sel, side: None }
    }
    fn job(mut self, f: impl Fn(Vec<String>) -> Result<(), String> + Send + Sync + 'static, after: impl Fn(&mut Ctx) + 'static) -> Form {
        self.job = Some(Arc::new(f));
        self.after = act(after);
        self
    }
    fn save(&mut self, x: &mut Ctx) {
        for r in &self.rows {
            match r {
                Row::Check(_, k, v) => store::set(k, json!(v)),
                Row::Pick(_, k, o, i) => store::set(k, o[*i].1.clone()),
                _ => {}
            }
        }
        let Some(j) = self.job.clone() else { return x.back() };
        if self.wait.is_some() {
            return;
        }
        let v: Vec<String> = self.rows.iter().filter_map(|r| if let Row::Field(_, v, _) = r { Some(v.clone()) } else { None }).collect();
        if v.iter().any(|s| s.trim().is_empty()) {
            self.error = Some("Vul eerst alle velden in.".into());
            return;
        }
        self.error = None;
        let slot: Slot<_> = Arc::default();
        self.wait = Some(slot.clone());
        std::thread::spawn(move || {
            let out = j(v);
            *slot.lock().unwrap() = Some(out);
        });
    }
    fn step(&mut self, d: i64) -> bool {
        let mut i = self.sel as i64 + d;
        while let Some(r) = usize::try_from(i).ok().and_then(|i| self.rows.get(i)) {
            if !matches!(r, Row::Text(_)) {
                self.sel = i as usize;
                return true;
            }
            i += d;
        }
        false
    }
}
impl Page for Form {
    fn draw(&mut self, c: &mut Canvas, x: &mut Ctx, age: f32) {
        if age < 0.6 {
            x.moving = true;
        }
        let done = self.wait.as_ref().and_then(|s| s.lock().unwrap().take());
        if let Some(d) = done {
            self.wait = None;
            match d {
                Ok(()) => {
                    x.back();
                    (self.after.clone())(x);
                }
                Err(e) => self.error = Some(e),
            }
        }
        left_title(c, "instellingen", age);
        c.push();
        c.alpha(ease(age, 0.08, 0.3));
        c.text(&self.head.to_uppercase(), 476.0, 59.0, 28.0, W::Semibold, WHITE, Align::L);
        for (i, n) in [self.ok, "Annuleren"].iter().enumerate() {
            button(c, x, r(195.0, 151.0 + i as f32 * 51.0, 250.0, 46.0), n, "", self.side == Some(i) && x.live, Hit(73, i), 25.0, Align::L);
        }
        let mut y = 130.0;
        for i in 0..self.rows.len() {
            let on = self.side.is_none() && self.sel == i && x.live;
            match &self.rows[i] {
                Row::Text(t) => {
                    let n = c.para(t, 490.0, y, 560.0, 22.0, 28.0, W::Regular, hex(0x9BD0F5), 8);
                    y += n as f32 * 28.0 + 24.0;
                }
                Row::Check(l, _, v) => {
                    let b = r(490.0, y - 15.0, 30.0, 30.0);
                    if on {
                        glass(c, r(480.0, y - 24.0, 570.0, 48.0), 1.0);
                    }
                    c.rect(b, 3.0, al(hex(0x05204A), 0.7));
                    c.stroke(b, 3.0, 1.6, al(WHITE, 0.75), al(WHITE, 0.45));
                    if *v {
                        c.icon("check", b.cx(), b.cy(), 24.0, WHITE);
                    }
                    c.text_fit(l, 536.0, y, 505.0, 23.0, W::Regular, if on { WHITE } else { hex(0xA9D9F7) });
                    x.hot(c, r(480.0, y - 24.0, 570.0, 48.0), Hit(72, i));
                    y += 52.0;
                }
                Row::Pick(l, _, o, k) => {
                    let q = r(480.0, y - 24.0, 570.0, 48.0);
                    if on {
                        glass(c, q, 1.0);
                    }
                    c.text(l, 490.0, y, 23.0, W::Regular, if on { WHITE } else { hex(0xA9D9F7) }, Align::L);
                    c.icon("chev-r", 1034.0, y, 14.0, al(WHITE, if on { 1.0 } else { 0.4 }));
                    let w = c.text(&o[*k].0, 1016.0, y, 23.0, W::Semibold, WHITE, Align::R);
                    c.icon("chev-l", 1000.0 - w, y, 14.0, al(WHITE, if on { 1.0 } else { 0.4 }));
                    x.hot(c, q, Hit(72, i));
                    y += 52.0;
                }
                Row::Field(l, v, secret) => {
                    c.text(l, 490.0, y, 20.0, W::Regular, hex(0x9BD0F5), Align::L);
                    let q = r(486.0, y + 16.0, 560.0, 44.0);
                    c.rect(q, 3.0, al(hex(0x041B42), 0.72));
                    c.stroke(q, 3.0, if on { 2.2 } else { 1.2 }, al(WHITE, if on { 0.95 } else { 0.35 }), al(WHITE, if on { 0.7 } else { 0.25 }));
                    let t = if *secret { "•".repeat(v.chars().count()) } else { v.clone() };
                    let w = c.width(&t, 23.0, W::Regular);
                    c.push();
                    c.clip(r(q.x + 6.0, q.y, q.w - 12.0, q.h), [0.0; 4]);
                    let tx = q.x + 12.0 - (w - q.w + 32.0).max(0.0);
                    c.text(&t, tx, q.cy(), 23.0, W::Regular, WHITE, Align::L);
                    if on && x.time.fract() < 0.55 {
                        c.rect(r(tx + w + 2.0, q.y + 9.0, 2.0, 26.0), 0.0, WHITE);
                    }
                    c.pop();
                    x.hot(c, q, Hit(72, i));
                    y += 90.0;
                }
            }
        }
        if self.wait.is_some() {
            spinner(c, x, 520.0, y + 26.0, 0.8);
            c.text("Bezig met inloggen", 560.0, y + 26.0, 22.0, W::Regular, WHITE, Align::L);
        } else if let Some(e) = &self.error {
            c.para(e, 490.0, y + 10.0, 560.0, 22.0, 28.0, W::Semibold, hex(0xFFD27A), 4);
        }
        c.pop();
    }
    fn key(&mut self, k: Key, x: &mut Ctx) -> bool {
        let old = (self.sel, self.side);
        match (self.side, k) {
            (Some(i), Key::Up | Key::Down) => self.side = Some(1 - i),
            (Some(_), Key::Right) => self.side = None,
            (Some(0), Key::Enter) => {
                x.tock();
                self.save(x);
            }
            (Some(_), Key::Enter) => x.back(),
            (None, Key::Up) => {
                self.step(-1);
            }
            (None, Key::Down | Key::Tab) => {
                if !self.step(1) {
                    self.side = Some(0);
                }
            }
            (None, _) => match (&mut self.rows[self.sel], k) {
                (Row::Check(_, _, v), Key::Enter) => *v = !*v,
                (Row::Pick(_, _, o, i), Key::Enter | Key::Right) => *i = (*i + 1) % o.len(),
                (Row::Pick(_, _, o, i), Key::Left) => *i = (*i + o.len() - 1) % o.len(),
                (Row::Field(_, v, _), Key::Char(ch)) => v.push(ch),
                (Row::Field(_, v, _), Key::Erase) => {
                    v.pop();
                }
                (Row::Field(..), Key::Enter) => {
                    if !self.step(1) {
                        self.save(x);
                    }
                }
                (_, Key::Left) => self.side = Some(0),
                _ => return false,
            },
            _ => return false,
        }
        if old != (self.sel, self.side) {
            x.tick();
        }
        true
    }
    fn hover(&mut self, h: Hit, _: &mut Ctx) {
        // Tijdens het typen verspringt het veld alleen bij een klik.
        if h.0 == 73 {
            self.side = Some(h.1);
        }
    }
    fn click(&mut self, h: Hit, x: &mut Ctx) {
        match h {
            Hit(72, i) => {
                self.side = None;
                self.sel = i;
                if !matches!(self.rows[i], Row::Field(..)) {
                    self.key(Key::Enter, x);
                }
            }
            Hit(73, i) => {
                self.side = Some(i);
                self.key(Key::Enter, x);
            }
            _ => {}
        }
    }
    fn typing(&self) -> bool {
        self.side.is_none() && matches!(self.rows.get(self.sel), Some(Row::Field(..)))
    }
}

fn check(l: &'static str, k: &'static str, std: bool) -> Row {
    Row::Check(l, k, store::flag(k, std))
}
fn pick(l: &'static str, k: &'static str, o: &[(&str, Value)], std: Value) -> Row {
    let cur = Some(store::get(k)).filter(|v| !v.is_null()).unwrap_or(std);
    Row::Pick(l, k, o.iter().map(|o| (o.0.to_string(), o.1.clone())).collect(), o.iter().position(|o| o.1 == cur).unwrap_or(0))
}
fn field(l: &'static str, secret: bool) -> Row {
    Row::Field(l, String::new(), secret)
}

// ---- de instellingen zelf ----
pub fn settings() -> Menu {
    menu("Instellingen", || {
        vec![
            go("Algemeen", |x| {
                x.push(Form::new("Algemeen", "Opslaan", vec![check("Beginnen op volledig scherm", "volledig", false), check("Geluiden afspelen bij navigeren", "geluidjes", true)]))
            }),
            go("Tv", |x| x.push(tv_setup())),
            go("Afbeeldingen", |x| {
                x.push(Form::new("Afbeeldingen", "Opslaan", vec![pick("Elke foto blijft staan", "dia_seconden", &[("4 seconden", json!(4.0)), ("7 seconden", json!(7.0)), ("12 seconden", json!(12.0)), ("30 seconden", json!(30.0))], json!(7.0))]))
            }),
            go("Muziek", |x| x.push(music())),
            go("Mediabibliotheken", |x| x.push(libraries())),
            go("Jottacloud", |x| x.push(jotta())),
            go("Bijwerken", |x| x.push(updates())),
        ]
    })
}
fn updates() -> Menu {
    menu("Bijwerken", || {
        let on = store::flag("bijwerken", true);
        vec![
            go("Nu zoeken naar updates", |x| {
                x.say("Er wordt gezocht naar updates");
                x.todo.push(Cmd::Home);
                crate::update::check(true);
            }),
            go("Logboek kopiëren", |x| {
                let ok = arboard::Clipboard::new().and_then(|mut c| c.set_text(crate::logboek::tail())).is_ok();
                x.say(if ok { "Het logboek is gekopieerd. Je kunt het nu ergens plakken." } else { "Kopiëren lukte niet" });
            }),
            ("Automatisch zoeken bij het starten".into(), if on { "aan" } else { "uit" }.into(), act(move |_| store::set("bijwerken", json!(!on)))),
        ]
    })
    .note(|| format!("Je hebt versie {}.", crate::update::VERSION))
}
fn libraries() -> Menu {
    menu("Mediabibliotheken", || {
        [("Muziek", "muziek"), ("Afbeeldingen", "foto"), ("Video's", "video")].into_iter().map(|(n, k)| (n.to_string(), count(bieb::roots(k).len(), "map", "mappen"), act(move |x| x.push(roots(n, k))))).collect()
    })
    .note(|| "In deze mappen wordt gezocht naar je eigen bestanden.".into())
}
fn roots(name: &'static str, k: &'static str) -> Menu {
    menu(name, move || {
        let mut v = vec![go("Map toevoegen", move |x| {
            if let Some(d) = rfd::FileDialog::new().set_title("Map toevoegen").pick_folder() {
                let mut l = bieb::roots(k);
                let d = d.to_string_lossy().into_owned();
                if !l.contains(&d) {
                    l.push(d);
                    bieb::set_roots(k, l);
                    bieb::scan();
                    x.say("De map wordt doorzocht");
                }
            }
        })];
        for d in bieb::roots(k) {
            let n = std::path::Path::new(&d).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(d.clone());
            v.push((n.clone(), "verwijderen".into(), act(move |x| {
                let d = d.clone();
                x.push(Dialog::new("Mediabibliotheken", format!("“{n}” niet meer in de bibliotheek tonen? De bestanden zelf blijven staan."), vec![("Uit bibliotheek", act(move |_| {
                    bieb::set_roots(k, bieb::roots(k).into_iter().filter(|o| *o != d).collect());
                    bieb::scan();
                })), ("Annuleren", act(|_| ()))], 1));
            })));
        }
        v
    })
}

fn music() -> Menu {
    menu("Muziek", || {
        let on = bieb::local_music();
        let who = crate::spotify::state(|s| s.user.is_some()) || crate::spotify::known();
        vec![
            ("Lokale muziek tonen".into(), if on { "aan" } else { "uit" }.into(), act(move |x| {
                bieb::set_local_music(!on);
                x.say(if on { "Je ziet nu alleen muziek van Spotify" } else { "Muziek van deze computer staat er weer bij" });
            })),
            ("Spotify".into(), if who { "ingelogd" } else { "inloggen" }.into(), act(|x| x.push(spotify()))),
            ("Muziekmappen".into(), count(bieb::roots("muziek").len(), "map", "mappen"), act(|x| x.push(roots("Muziek", "muziek")))),
        ]
    })
    .note(|| "Muziek van Spotify en van deze computer staat samen in de muziekbibliotheek. Zet lokale muziek uit om alleen Spotify te zien.".into())
}
pub fn spotify() -> Menu {
    use crate::spotify::{Cmd, send, state};
    menu("Spotify", || {
        if state(|s| s.user.is_some()) {
            vec![go("Bibliotheek bijwerken", |x| {
                send(Cmd::Refresh(true));
                x.say("Je Spotify-bibliotheek wordt bijgewerkt");
            }), go("Afmelden", |_| send(Cmd::Logout))]
        } else {
            vec![go("Inloggen bij Spotify", |_| send(Cmd::Login))]
        }
    })
    .note(|| state(|s| match (&s.user, s.busy, &s.error) {
        (Some(u), ..) => format!("Je bent ingelogd als {u}."),
        (_, true, _) => "Je browser gaat open. Log daar in en kom dan hier terug.".into(),
        (_, _, Some(e)) => format!("Inloggen lukte niet: {e}"),
        _ => "Log in om je muziek en afspeellijsten te gebruiken. Hiervoor is Spotify Premium nodig.".into(),
    }))
}
pub fn jotta() -> Menu {
    menu("Jottacloud", || {
        if crate::jotta::user().is_some() {
            vec![go("Foto's en video's bijwerken", |x| {
                crate::jotta::load(true);
                x.say("Je foto's worden bijgewerkt");
            }), go("Afmelden", |_| crate::jotta::logout())]
        } else {
            vec![go("Inloggen met een token", |x| {
                x.push(Form::new("Jottacloud", "Inloggen", vec![Row::Text("Maak op jottacloud.com bij Instellingen > Beveiliging een persoonlijk inlogtoken en plak het hier. Een token werkt maar één keer.".into()), field("Inlogtoken", true)]).job(|v| crate::jotta::login(&v[0]), |x| {
                    crate::jotta::load(true);
                    x.say("Je bent ingelogd bij Jottacloud");
                }))
            })]
        }
    })
    .note(|| match crate::jotta::user() {
        Some(u) => format!("Je bent ingelogd als {u}."),
        None => "Toon je foto's en video's uit Jottacloud.".into(),
    })
}
fn tv_ready(x: &mut Ctx) {
    iptv::load(true);
    x.say("Je zenders en films worden opgehaald");
}
pub fn tv_setup() -> Menu {
    menu("Tv", || {
        let mut v = vec![];
        if iptv::profile().is_some() {
            v.push(go("Zenders en gids bijwerken", tv_ready));
        }
        v.push(go("IPTIMTV-account", |x| x.push(Form::new("IPTIMTV", "Inloggen", vec![field("Gebruikersnaam", false), field("Wachtwoord", true)]).job(|v| iptv::login_account(&v[0], &v[1]), tv_ready))));
        v.push(go("IPTV-aanbieder (Xtream)", |x| x.push(Form::new("IPTV-aanbieder", "Inloggen", vec![field("Serveradres", false), field("Gebruikersnaam", false), field("Wachtwoord", true)]).job(|v| iptv::login_xtream(&v[0], &v[1], &v[2]), tv_ready))));
        v.push(go("Afspeellijst (M3U)", |x| x.push(Form::new("Afspeellijst", "Opslaan", vec![field("Webadres van de lijst", false)]).job(|v| iptv::login_m3u(&v[0]), tv_ready))));
        if iptv::profile().is_some() {
            v.push(go("Afmelden", |_| {
                store::set("iptv", Value::Null);
                iptv::load(false);
            }));
        }
        v
    })
    .note(|| if iptv::profile().is_some() { let n = bieb::read(|b| b.catalog.channels.len()); format!("Je bent ingelogd. Er staan {n} zenders klaar.") } else { "Kies hoe je wilt inloggen voor tv, films en series.".into() })
}

pub fn quit(x: &mut Ctx) {
    let n = crate::opname::count();
    let t = if n > 0 { "Er loopt nog een opname. Die stopt als je afsluit." } else { "Wilt u Mediacentrum afsluiten?" };
    x.push(Dialog::new("Afsluiten", t, vec![("Afsluiten", act(|x| x.todo.push(Cmd::Quit))), ("Annuleren", act(|_| ()))], 0));
}

// ---- zoeken ----
pub struct Search {
    q: String,
    asked: String,
    typed: f32,
    rev: u64,
    hits: Vec<Item>,
    stations: Slot<Vec<bieb::Station>>,
    radio: Vec<bieb::Station>,
    sel: usize,
    top: An,
    music: bool,
}
impl Search {
    pub fn music() -> Search {
        Search { music: true, ..Search::new() }
    }
    pub fn new() -> Search {
        Search { music: false, q: String::new(), asked: String::new(), typed: 0.0, rev: 0, hits: vec![], stations: Arc::default(), radio: vec![], sel: 0, top: An::default() }
    }
    fn find(&mut self) {
        let q = self.q.trim().to_lowercase();
        self.hits.clear();
        if q.chars().count() < 2 {
            return;
        }
        let has = |s: &str| s.to_lowercase().contains(&q);
        let mut songs: Vec<bieb::T> = bieb::all_tracks().into_iter().filter(|t| has(&t.title) || has(&t.artist) || has(&t.album)).take(30).collect();
        crate::spotify::state(|s| {
            if let Some((_, l)) = s.found.as_ref().filter(|f| f.0 == self.asked) {
                for t in l {
                    if !songs.iter().any(|o| o.id == t.id) {
                        songs.push(t.clone());
                    }
                }
            }
        });
        let all = std::rc::Rc::new(songs);
        for (i, t) in all.iter().enumerate() {
            let l = all.clone();
            self.hits.push(Item::new(t.title.clone(), act(move |x| pages::listen(x, l.to_vec(), i))).sub(t.artist.clone(), "Muziek").img(t.art.clone(), "note"));
        }
        let cat = if self.music { Default::default() } else { bieb::read(|b| b.catalog.clone()) };
        let chans = std::rc::Rc::new(cat.channels.iter().filter(|c| has(&c.name)).take(20).cloned().collect::<Vec<_>>());
        for (i, ch) in chans.iter().enumerate() {
            let l = chans.clone();
            self.hits.push(Item::new(ch.name.clone(), act(move |x| pages::channel(x, l.clone(), i))).sub("", "Zender").img(ch.logo.clone(), "tv"));
        }
        for m in cat.movies.iter().filter(|m| has(&m.name)).take(30) {
            let o = m.clone();
            self.hits.push(Item::new(m.name.clone(), act(move |x| pages::movie(x, &o))).sub("", "Film").img(m.poster.clone(), "film"));
        }
        for s in cat.shows.iter().filter(|m| has(&m.name)).take(30) {
            let o = s.clone();
            self.hits.push(Item::new(s.name.clone(), act(move |x| pages::show(x, &o))).sub("", "Serie").img(s.poster.clone(), "tv"));
        }
        for s in &self.radio {
            let o = s.clone();
            self.hits.push(Item::new(s.name.clone(), act(move |x| pages::listen(x, vec![pages::station(&o)], 0))).sub("", "Radio").img(s.logo.clone(), "radio"));
        }
        self.sel = self.sel.min(self.hits.len().saturating_sub(1));
    }
}
impl Page for Search {
    fn draw(&mut self, c: &mut Canvas, x: &mut Ctx, age: f32) {
        // Pas online zoeken als het typen even stilvalt.
        let q = self.q.trim().to_string();
        if q.chars().count() >= 2 && q != self.asked && x.time - self.typed > 0.5 {
            self.asked = q.clone();
            crate::spotify::send(crate::spotify::Cmd::Search(q.clone()));
            let slot: Slot<_> = Arc::default();
            self.stations = slot.clone();
            std::thread::spawn(move || {
                let l = crate::radio::find(&q).unwrap_or_default();
                *slot.lock().unwrap() = Some(l.into_iter().take(12).collect());
            });
        }
        let got = self.stations.lock().unwrap().take();
        if let Some(l) = got {
            self.radio = l;
            self.rev = 0;
        }
        if self.rev != bieb::rev() {
            self.rev = bieb::rev();
            self.find();
        }
        left_title(c, if self.music { "zoeken in muziek" } else { "zoeken" }, age);
        c.push();
        c.alpha(ease(age, 0.1, 0.3));
        let b = r(211.0, 151.0, 231.0, 48.0);
        c.rect(b, 2.0, hex(0xF2F4F6));
        c.stroke(b, 2.0, 1.5, hex(0x9FB4C6), WHITE);
        c.push();
        c.clip(r(b.x + 4.0, b.y, b.w - 8.0, b.h), [0.0; 4]);
        let w = c.width(&self.q, 25.0, W::Regular);
        let tx = b.x + 10.0 - (w - b.w + 28.0).max(0.0);
        c.text(&self.q, tx, b.cy(), 25.0, W::Regular, hex(0x10233C), Align::L);
        if x.time.fract() < 0.55 {
            c.rect(r(tx + w + 1.0, b.y + 9.0, 2.0, 30.0), 0.0, hex(0x10233C));
        }
        c.pop();
        if self.hits.is_empty() {
            let t = if q_len(&self.q) < 2 { "Voer letters in om een zoekactie uit te voeren. Met pijl omlaag en Enter kiest u daarna een resultaat." } else { "Er zijn geen resultaten gevonden." };
            c.para(t, 476.0, 156.0, 560.0, 22.0, 27.0, W::Regular, hex(0x9BD0F5), 4);
        }
        self.top.to = (self.sel as f32 - 5.0).max(0.0);
        let top = self.top.step(x, 13.0);
        c.clip(r(460.0, 134.0, c.w - 480.0, 520.0), [0.0; 4]);
        for i in top as usize..(top as usize + 9).min(self.hits.len()) {
            let it = self.hits[i].clone();
            let y = 174.0 + (i as f32 - top) * 58.0;
            let k = r(468.0, y - 28.0, 700.0, 56.0);
            let on = i == self.sel && x.live;
            if on {
                glass(c, k, 1.0);
            }
            tile(c, x, it.img.as_deref(), false, r(476.0, y - 23.0, 46.0, 46.0), it.icon, 0.0);
            c.text_fit(&it.title, 539.0, y - if it.line2.is_empty() { 0.0 } else { 11.0 }, 510.0, 23.0, if on { W::Semibold } else { W::Regular }, WHITE);
            c.text_fit(&it.line2, 539.0, y + 14.0, 510.0, 18.0, W::Regular, hex(0x9BD0F5));
            c.text(&it.line3, 1154.0, y, 19.0, W::Regular, hex(0x9BD0F5), Align::R);
            x.hot(c, k, Hit(81, i));
        }
        c.pop();
    }
    fn key(&mut self, k: Key, x: &mut Ctx) -> bool {
        match k {
            Key::Char(ch) => self.q.push(ch),
            Key::Erase => {
                self.q.pop();
            }
            Key::Up => {
                self.sel = self.sel.saturating_sub(1);
                return true;
            }
            Key::Down => {
                self.sel = (self.sel + 1).min(self.hits.len().saturating_sub(1));
                return true;
            }
            Key::Enter => {
                if let Some(i) = self.hits.get(self.sel) {
                    x.tock();
                    (i.act.clone())(x);
                }
                return true;
            }
            _ => return false,
        }
        self.typed = x.time;
        self.sel = 0;
        self.radio.clear();
        self.rev = 0;
        true
    }
    fn hover(&mut self, h: Hit, _: &mut Ctx) {
        if h.0 == 81 {
            self.sel = h.1;
        }
    }
    fn typing(&self) -> bool {
        true
    }
}
fn q_len(s: &str) -> usize {
    s.trim().chars().count()
}

// ---- weer ----
struct Day {
    name: String,
    code: i64,
    hi: f64,
    lo: f64,
    rain: i64,
}
struct Report {
    place: String,
    temp: f64,
    code: i64,
    wind: f64,
    days: Vec<Day>,
}
pub struct Weather {
    slot: Slot<Result<Report, String>>,
    got: Option<Result<Report, String>>,
    place: String,
}
fn sky(code: i64) -> (&'static str, &'static str) {
    match code {
        0 => ("sun", "Zonnig"),
        1 | 2 => ("sun", "Licht bewolkt"),
        3 => ("cloud", "Bewolkt"),
        45 | 48 => ("cloud", "Mist"),
        51..=57 => ("rain", "Motregen"),
        61..=67 | 80..=82 => ("rain", "Regen"),
        71..=77 | 85 | 86 => ("cloud", "Sneeuw"),
        95..=99 => ("rain", "Onweer"),
        _ => ("cloud", ""),
    }
}
fn forecast(place: &str) -> Result<Report, String> {
    use chrono::Datelike;
    let g = net::json(&format!("https://geocoding-api.open-meteo.com/v1/search?count=1&language=nl&name={}", net::enc(place)), "")?;
    let p = &g["results"][0];
    let (Some(la), Some(lo)) = (p["latitude"].as_f64(), p["longitude"].as_f64()) else { return Err(format!("“{place}” is niet gevonden")) };
    let v = net::json(&format!("https://api.open-meteo.com/v1/forecast?latitude={la:.2}&longitude={lo:.2}&current=temperature_2m,weather_code,wind_speed_10m&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max&timezone=auto&forecast_days=6"), "")?;
    let d = &v["daily"];
    let days = (0..d["time"].as_array().map_or(0, |a| a.len()))
        .map(|i| Day {
            name: d["time"][i].as_str().and_then(|t| t.parse::<chrono::NaiveDate>().ok()).map(|t| if i == 0 { "vandaag" } else { DAYS[t.weekday().num_days_from_monday() as usize] }).unwrap_or("").into(),
            code: d["weather_code"][i].as_i64().unwrap_or(-1),
            hi: d["temperature_2m_max"][i].as_f64().unwrap_or(0.0),
            lo: d["temperature_2m_min"][i].as_f64().unwrap_or(0.0),
            rain: d["precipitation_probability_max"][i].as_i64().unwrap_or(0),
        })
        .collect();
    let c = &v["current"];
    Ok(Report { place: p["name"].as_str().unwrap_or(place).into(), temp: c["temperature_2m"].as_f64().unwrap_or(0.0), code: c["weather_code"].as_i64().unwrap_or(-1), wind: c["wind_speed_10m"].as_f64().unwrap_or(0.0), days })
}
impl Weather {
    pub fn new() -> Weather {
        Weather { slot: Arc::default(), got: None, place: String::new() }
    }
}
fn ask_place(x: &mut Ctx) {
    x.push(Form::new("Weer", "Opslaan", vec![field("Plaats", false)]).job(|v| {
        store::set("weerplaats", json!(v[0].trim()));
        Ok(())
    }, |_| ()));
}
impl Page for Weather {
    fn draw(&mut self, c: &mut Canvas, x: &mut Ctx, age: f32) {
        title(c, "weer", age);
        let place = store::text("weerplaats");
        if place != self.place {
            self.place = place.clone();
            self.got = None;
            let slot: Slot<_> = Arc::default();
            self.slot = slot.clone();
            std::thread::spawn(move || {
                let v = forecast(&place);
                *slot.lock().unwrap() = Some(v);
            });
        }
        let new = self.slot.lock().unwrap().take();
        if new.is_some() {
            self.got = new;
        }
        c.push();
        c.alpha(ease(age, 0.1, 0.3));
        link(c, x, "search", "plaats kiezen", 211.0, 110.0, x.live, TEAL, Hit(91, 0));
        match &self.got {
            None if self.place.is_empty() => {
                c.para("Kies eerst je plaats.", 211.0, 252.0, 660.0, 28.0, 35.0, W::Semilight, WHITE, 2);
            }
            None => spinner(c, x, c.w / 2.0, 360.0, 1.0),
            Some(Err(e)) => {
                c.para(&format!("Het weer kon niet worden opgehaald: {e}."), 211.0, 252.0, 660.0, 28.0, 35.0, W::Semilight, WHITE, 4);
            }
            Some(Ok(w)) => {
                let (ic, t) = sky(w.code);
                c.icon(ic, 270.0, 262.0, 110.0, WHITE);
                c.text(&format!("{:.0}°", w.temp), 360.0, 250.0, 92.0, W::Light, WHITE, Align::L);
                c.text(&w.place, 540.0, 226.0, 32.0, W::Semilight, WHITE, Align::L);
                c.text(&format!("{t}   wind {:.0} km/u", w.wind), 540.0, 266.0, 22.0, W::Regular, hex(0x9BD0F5), Align::L);
                for (i, d) in w.days.iter().enumerate() {
                    let q = r(211.0 + i as f32 * 145.0, 372.0, 139.0, 196.0);
                    c.grad_v(q, 0.0, al(hex(0x2A72A8), 0.7), al(hex(0x1C4C86), 0.7));
                    c.text(&d.name, q.cx(), 396.0, 20.0, W::Semibold, WHITE, Align::C);
                    c.icon(sky(d.code).0, q.cx(), 448.0, 54.0, WHITE);
                    c.text(&format!("{:.0}°  {:.0}°", d.hi, d.lo), q.cx(), 506.0, 24.0, W::Regular, WHITE, Align::C);
                    c.text(&format!("{}% regen", d.rain), q.cx(), 540.0, 18.0, W::Regular, hex(0x9BD0F5), Align::C);
                }
                c.text("Bron: Open-Meteo", 211.0, 604.0, 17.0, W::Regular, DIM, Align::L);
            }
        }
        c.pop();
    }
    fn key(&mut self, k: Key, x: &mut Ctx) -> bool {
        if k == Key::Enter {
            ask_place(x);
        }
        k == Key::Enter
    }
}
