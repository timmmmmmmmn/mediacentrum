//! De bibliotheken: muziek, foto's, video's, films, series, opnamen, zenders, radio en extra's.

use crate::bieb::{self, Folder, Foto, Station, T, Track};
use crate::film::{self, resume};
use crate::iptv::{self, Channel, Movie, Show};
use crate::lijst::{Item, Lijst, Look, tab};
use crate::panel::{Dialog, Panel, head, line};
use crate::spotify;
use crate::store;
use crate::ui::*;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

const NO_MUSIC: &str = "Er staat nog geen muziek in deze bibliotheek. Log in bij Spotify of zet lokale muziek aan via Taken > Instellingen > Muziek.";

fn low(s: &str) -> String {
    s.trim_start_matches(|c: char| !c.is_alphanumeric()).to_lowercase()
}
/// Alle nummers per naam bij elkaar, op alfabet.
fn group(f: impl Fn(&Track) -> Option<(String, String)>) -> Vec<((String, String), Vec<T>)> {
    let mut m: BTreeMap<(String, String), ((String, String), Vec<T>)> = BTreeMap::new();
    bieb::read(|b| {
        for t in b.local.iter().chain(&b.spotify) {
            if let Some(k) = f(t).filter(|k| !k.0.trim().is_empty()) {
                m.entry((low(&k.0), k.1.to_lowercase())).or_insert_with(|| (k, vec![])).1.push(t.clone());
            }
        }
    });
    m.into_values().collect()
}
fn art_of(l: &[T]) -> Option<String> {
    l.iter().find_map(|t| t.art.clone())
}
fn secs(l: &[T]) -> f64 {
    l.iter().map(|t| t.dur).sum()
}

pub fn listen(x: &mut Ctx, l: Vec<T>, at: usize) {
    if l.is_empty() {
        return x.say("Hier staat geen muziek in");
    }
    x.film = None;
    x.speler.play(l, at);
    x.push(crate::now::Now::new());
}
fn shuffled(x: &mut Ctx, l: Vec<T>) {
    if l.is_empty() {
        return x.say(NO_MUSIC);
    }
    let l: Vec<T> = crate::speler::mix_up(l.len()).into_iter().take(300).map(|i| l[i].clone()).collect();
    listen(x, l, 0);
}

pub fn album(x: &mut Ctx, name: &str, by: &str) {
    let mut l: Vec<T> = bieb::read(|b| b.local.iter().chain(&b.spotify).filter(|t| t.album == name && t.by() == by).cloned().collect());
    l.sort_by_key(|t| (t.no, t.title.clone()));
    if l.is_empty() {
        return x.say("Dit album staat niet in je bibliotheek");
    }
    let year = l.iter().map(|t| t.year).max().filter(|y| *y > 0).map(|y| y.to_string()).unwrap_or_default();
    let info = [count(l.len(), "nummer", "nummers"), clock(secs(&l)), year].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("   ");
    x.push(tracks_panel("album", name, by, &info, art_of(&l), l));
}

/// Detailpaneel met afspelen, toevoegen en de nummers.
fn tracks_panel(kind: &str, name: &str, by: &str, info: &str, art: Option<String>, l: Vec<T>) -> Panel {
    let l = Rc::new(l);
    let (a, b, c) = (l.clone(), l.clone(), l.clone());
    let mut p = Panel::new(&format!("{kind}  acties"), [name, by, info], art, "note")
        .link("plus", "toevoegen aan nu afspelen", move |x| {
            x.speler.add(b.to_vec());
            x.say("Toegevoegd aan nu afspelen");
        })
        .link("play", &format!("{kind} afspelen"), move |x| {
            x.back();
            listen(x, a.to_vec(), 0)
        });
    let (n, y, i, g) = (name.to_string(), by.to_string(), info.to_string(), p.img.clone());
    let k = kind.to_string();
    p.alt = Some(act(move |x| {
        let (l, who) = (c.clone(), y.clone());
        let mut p = Panel::new(&format!("acties  {k}"), [&n, &y, &i], g.clone(), "note").link("shuffle", "willekeurig afspelen", move |x| {
            x.back();
            shuffled(x, l.to_vec())
        });
        if k == "album" {
            p = p.link("user", "naar artiest", move |x| x.push(artist(&who)));
        }
        let (k, n, y, i, g, l) = (k.clone(), n.clone(), y.clone(), i.clone(), g.clone(), c.clone());
        p.alt = Some(act(move |x| x.push(tracks_panel(&k, &n, &y, &i, g.clone(), l.to_vec()))));
        x.push(p);
    }));
    if kind == "album" {
        p.stars = Some(format!("album:{name}|{by}"));
    }
    p.list = song_lines(&l);
    p
}
fn song_lines(l: &Rc<Vec<T>>) -> Vec<crate::panel::Line> {
    l.iter()
        .enumerate()
        .take(1500)
        .map(|(i, t)| {
            let l = l.clone();
            line(t.title.clone(), if t.dur > 0.0 { clock(t.dur) } else { String::new() }, move |x| song(x, l.clone(), i))
        })
        .collect()
}
/// Eén nummer: afspelen, waarderen, naar album of artiest.
fn song(x: &mut Ctx, l: Rc<Vec<T>>, i: usize) {
    let t = l[i].clone();
    let (t1, t2, t3, t4) = (t.clone(), t.clone(), t.clone(), t.clone());
    let mut p = Panel::new("details van nummer", [&t.title, &format!("{}   {}", t.artist, t.album), &if t.dur > 0.0 { clock(t.dur) } else { String::new() }], t.art.clone(), "note")
        .link("plus", "toevoegen aan nu afspelen", move |x| {
            x.speler.add(vec![t1.clone()]);
            x.say("Toegevoegd aan nu afspelen");
        })
        .link("play", "nummer afspelen", move |x| {
            x.back();
            listen(x, l.to_vec(), i)
        });
    p.list.push(head("extra opties"));
    if !t.album.is_empty() {
        p.list.push(line("Naar album", "", move |x| album(x, &t2.album, t2.by())));
    }
    if !t.artist.is_empty() {
        p.list.push(line("Naar artiest", "", move |x| x.push(artist(t3.by()))));
    }
    p.list.push(line("Muziek kopen", "", move |x| buy(x, &t4)));
    p.stars = Some(t.id.clone());
    x.push(p);
}
/// "Muziek kopen" opent het nummer in je browser bij Spotify.
pub fn buy(x: &mut Ctx, t: &Track) {
    let u = match t.id.strip_prefix("spotify:track:") {
        Some(id) => format!("https://open.spotify.com/track/{id}"),
        None => format!("https://open.spotify.com/search/{}", crate::net::enc(&format!("{} {}", t.artist, t.title))),
    };
    let ok = if cfg!(target_os = "macos") { std::process::Command::new("open").arg(&u).spawn() } else if cfg!(windows) { std::process::Command::new("explorer").arg(&u).spawn() } else { std::process::Command::new("xdg-open").arg(&u).spawn() };
    x.say(if ok.is_ok() { "Het nummer opent in je browser" } else { "De browser kon niet worden geopend" });
}
fn song_items(l: Vec<T>) -> Vec<Item> {
    let l = Rc::new(l);
    l.iter()
        .enumerate()
        .map(|(i, t)| {
            let all = l.clone();
            let mut it = Item::new(t.title.clone(), act(move |x| song(x, all.clone(), i))).sub([t.artist.as_str(), t.album.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join("   "), "");
            it.stars = Some(t.id.clone());
            it
        })
        .collect()
}
fn album_items(f: impl Fn(&Track) -> bool) -> Vec<Item> {
    group(|t| f(t).then(|| (t.album.clone(), t.by().to_string())))
        .into_iter()
        .map(|((name, by), l)| {
            let year = l.iter().map(|t| t.year).max().filter(|y| *y > 0).map(|y| format!("   {y}")).unwrap_or_default();
            let sub = format!("{}   {}{year}", count(l.len(), "nummer", "nummers"), clock(secs(&l)));
            let (n, b) = (name.clone(), by.clone());
            Item::new(name, act(move |x| album(x, &n, &b))).sub(by, sub).img(art_of(&l), "note")
        })
        .collect()
}
fn artist(name: &str) -> Lijst {
    let (a, b, c) = (name.to_string(), name.to_string(), name.to_string());
    Lijst::new(&name.to_lowercase(), vec![("play", "alles afspelen", act(move |x| {
        let l = bieb::all_tracks().into_iter().filter(|t| t.by() == c || t.artist == c).collect();
        listen(x, l, 0)
    }))], vec![
        tab("albums", Look::Covers, NO_MUSIC, move || album_items(|t| t.by() == a || t.artist == a)),
        tab("nummers", Look::Songs, NO_MUSIC, move || song_items(bieb::all_tracks().into_iter().filter(|t| t.by() == b || t.artist == b).collect())),
    ], &["muziek"])
}
/// Genres, componisten en jaren: een lijst die naar de albums doorverwijst.
fn by_field(f: fn(&Track) -> String) -> Vec<Item> {
    group(|t| Some((f(t), String::new())))
        .into_iter()
        .map(|((n, _), l)| {
            let name = n.clone();
            Item::new(n, act(move |x| {
                let (a, b) = (name.clone(), name.clone());
                x.push(Lijst::new(&name.to_lowercase(), vec![], vec![
                    tab("albums", Look::Covers, NO_MUSIC, move || album_items(|t| f(t) == a)),
                    tab("nummers", Look::Songs, NO_MUSIC, move || song_items(bieb::all_tracks().into_iter().filter(|t| f(t) == b).collect())),
                ], &["muziek"]))
            }))
            .sub(format!("{}   {}", count(l.len(), "nummer", "nummers"), clock(secs(&l))), "")
        })
        .collect()
}
fn auto_lists() -> Vec<(&'static str, Vec<T>)> {
    let all = bieb::all_tracks();
    let recent = now() - 31 * 86400;
    let plays = store::get("gespeeld");
    let n = |t: &T| plays.get(&t.id).and_then(|v| v.as_u64()).unwrap_or(0);
    let stars = store::get("sterren");
    let st = |t: &T| stars.get(&t.id).and_then(|v| v.as_u64()).unwrap_or(0);
    let mut most: Vec<T> = all.iter().filter(|t| n(t) > 0).cloned().collect();
    most.sort_by_key(|t| std::cmp::Reverse(n(t)));
    most.truncate(100);
    vec![
        ("Alle muziek", all.clone()),
        ("Muziek toegevoegd in afgelopen maand", all.iter().filter(|t| t.added > recent).cloned().collect()),
        ("Muziek met 4 of 5 sterren", all.iter().filter(|t| st(t) >= 4).cloned().collect()),
        ("Muziek met 5 sterren", all.iter().filter(|t| st(t) == 5).cloned().collect()),
        ("Muziek die het meest is afgespeeld", most),
    ]
}
fn playlists() -> Vec<Item> {
    let mut v: Vec<Item> = bieb::read(|b| b.playlists.clone())
        .into_iter()
        .map(|p| {
            let sub = count(p.count, "nummer", "nummers");
            Item::new(p.name.clone(), act(move |x| playlist(x, &p.id))).sub(format!("Spotify   {sub}"), "")
        })
        .collect();
    for (name, l) in auto_lists() {
        let sub = format!("{}   {}", count(l.len(), "nummer", "nummers"), clock(secs(&l)));
        v.push(Item::new(name, act(move |x| x.push(tracks_panel("afspeellijst", name, "Automatische afspeellijst", &sub, art_of(&l), l.clone())))).sub("Automatische afspeellijst", ""));
    }
    v
}
fn playlist(x: &mut Ctx, id: &str) {
    let get = {
        let id = id.to_string();
        move || bieb::read(|b| b.playlists.iter().find(|p| p.id == id).cloned())
    };
    let Some(p) = get() else { return };
    let title = p.name.clone();
    if let Some(l) = p.tracks {
        return x.push(tracks_panel("afspeellijst", &title, "Spotify", &count(l.len(), "nummer", "nummers"), p.art, l));
    }
    spotify::send(spotify::Cmd::OpenPlaylist(p.id.clone()));
    let mut w = Panel::new("afspeellijst  acties", [&title, "Spotify", &count(p.count, "nummer", "nummers")], p.art.clone(), "note");
    w.loading = true;
    w.more = Some(Box::new(move |w| {
        if let Some(p) = get() {
            if let Some(l) = p.tracks {
                let full = tracks_panel("afspeellijst", &p.name, "Spotify", &count(l.len(), "nummer", "nummers"), p.art, l);
                w.links = full.links;
                w.list = full.list;
                w.loading = false;
            }
        }
    }));
    x.push(w);
}

pub fn music() -> Lijst {
    Lijst::new("muziek", vec![("play", "alles afspelen", act(|x| shuffled(x, bieb::all_tracks()))), ("note", "Spotify", act(|x| x.push(crate::forms::spotify()))), ("search", "zoeken", act(|x| x.push(crate::forms::Search::music())))], vec![
        tab("albums", Look::Covers, NO_MUSIC, || album_items(|_| true)),
        tab("artiesten", Look::Songs, NO_MUSIC, || {
            group(|t| Some((t.by().to_string(), String::new())))
                .into_iter()
                .map(|((n, _), l)| {
                    let name = n.clone();
                    Item::new(n, act(move |x| x.push(artist(&name)))).sub(format!("{}   {}", count(l.len(), "nummer", "nummers"), clock(secs(&l))), "")
                })
                .collect()
        }),
        tab("genres", Look::Songs, NO_MUSIC, || by_field(|t| t.genre.clone())),
        tab("nummers", Look::Songs, NO_MUSIC, || song_items(bieb::all_tracks())),
        tab("afspeellijsten", Look::Songs, NO_MUSIC, playlists),
        tab("componisten", Look::Songs, NO_MUSIC, || by_field(|t| t.composer.clone())),
        tab("jaar", Look::Songs, NO_MUSIC, || by_field(|t| if t.year > 0 { t.year.to_string() } else { String::new() })),
        tab("gedeeld", Look::Covers, "Log in bij Spotify om hier de muziek uit je Spotify-bibliotheek te zien.", || album_items(|t| t.is_spotify())),
    ], &["muziek", "spotify"])
}
pub fn play_favorites(x: &mut Ctx) {
    let mut l = auto_lists();
    let best = l.swap_remove(2).1;
    if best.is_empty() {
        x.say("Nog niets met 4 of 5 sterren: je hoort alles door elkaar");
        return shuffled(x, bieb::all_tracks());
    }
    shuffled(x, best);
}

pub fn station(s: &Station) -> T {
    Arc::new(Track { id: s.url.clone(), title: s.name.clone(), artist: "Radio".into(), album: s.tags.chars().take(60).collect(), art: s.logo.clone(), genre: "radio".into(), ..Default::default() })
}
pub fn radio() -> Lijst {
    if bieb::read(|b| b.radio.is_empty()) {
        crate::radio::load();
    }
    fn items(l: Vec<Station>, fav: bool) -> Vec<Item> {
        l.into_iter()
            .map(|s| {
                let mut i = Item::new(s.name.clone(), act({
                    let s = s.clone();
                    move |x| {
                        let (a, b) = (s.clone(), s.clone());
                        x.push(Panel::new("radio  acties", [&s.name, "Radio", &s.tags], s.logo.clone(), "radio").link("play", "zender afspelen", move |x| {
                            x.back();
                            listen(x, vec![station(&a)], 0)
                        }).link("star", if fav { "uit favorieten halen" } else { "bij favorieten zetten" }, move |x| {
                            let mut l: Vec<serde_json::Value> = store::get("radio_favorieten").as_array().cloned().unwrap_or_default();
                            let had = l.len();
                            l.retain(|o| o["url"] != b.url);
                            let on = l.len() == had;
                            if on {
                                l.push(serde_json::json!({ "name": b.name, "url": b.url, "logo": b.logo, "tags": b.tags }));
                            }
                            store::set("radio_favorieten", serde_json::json!(l));
                            bieb::change(|_| ());
                            x.say(if on { "Staat bij je favorieten" } else { "Uit je favorieten gehaald" });
                        }))
                    }
                })).sub(s.tags.clone(), "").img(s.logo.clone(), "radio");
                i.logo = true;
                i
            })
            .collect()
    }
    Lijst::new("radio", vec![("search", "zender zoeken", act(|x| x.push(crate::forms::Search::new())))], vec![
        tab("zenders", Look::Photos, "Er zijn geen radiozenders gevonden.", || items(bieb::read(|b| b.radio.clone()), false)),
        tab("favorieten", Look::Photos, "Je hebt nog geen favoriete zenders. Open een zender en kies ‘bij favorieten zetten’.", || {
            let t = |v: &serde_json::Value, k: &str| v[k].as_str().unwrap_or("").to_string();
            items(store::get("radio_favorieten").as_array().into_iter().flatten().map(|v| Station { name: t(v, "name"), url: t(v, "url"), logo: v["logo"].as_str().map(String::from), tags: t(v, "tags") }).collect(), true)
        }),
    ], &["radio"])
}

// ---- foto's en video's ----
const NO_PHOTO: &str = "Er bevinden zich nog geen items in deze bibliotheek. Log in bij Jottacloud of voeg een map toe via Taken > Instellingen > Mediabibliotheken.";

fn folders() -> Vec<Folder> {
    bieb::read(|b| b.folders.iter().chain(&b.cloud).filter(|f| f.items.iter().any(|i| !i.video)).cloned().collect())
}
fn photo_items(l: Vec<Foto>) -> Vec<Item> {
    let l = Rc::new(l);
    l.iter()
        .enumerate()
        .map(|(i, f)| {
            let all = l.clone();
            let mut it = Item::new(f.name.clone(), act(move |x| crate::slides::show(x, all.to_vec(), i, false))).sub(date(f.date), "").img(Some(f.key.clone()), "photo");
            it.stars = Some(f.key.clone());
            it
        })
        .collect()
}
fn folder_items(l: Vec<(String, String, Vec<Foto>)>) -> Vec<Item> {
    l.into_iter()
        .map(|(name, extra, items)| {
            let minis = items.iter().filter(|i| !i.video).take(3).map(|i| i.key.clone()).collect();
            let n = count(items.len(), "item", "items");
            let title = name.clone();
            let when = items.iter().map(|i| i.date).max().unwrap_or(0);
            let mut it = Item::new(name, act(move |x| {
                let (a, b) = (items.clone(), items.clone());
                x.push(Lijst::new(&title.to_lowercase(), vec![("play", "diavoorstelling weergeven", act(move |x| crate::slides::show(x, b.clone(), 0, true)))], vec![tab("", Look::Photos, NO_PHOTO, move || mixed(&a))], &[]))
            }))
            .sub([date(when), extra].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("   "), n);
            it.minis = Some(minis);
            it.icon = "folder";
            it
        })
        .collect()
}
fn mixed(l: &[Foto]) -> Vec<Item> {
    let photos: Vec<Foto> = l.iter().filter(|f| !f.video).cloned().collect();
    let mut v = photo_items(photos);
    v.extend(video_items(l.iter().filter(|f| f.video).cloned().collect()));
    v
}
fn by_time(f: fn(i64) -> String) -> Vec<Item> {
    let mut all = crate::slides::everything();
    all.sort_by_key(|f| -f.date);
    let mut out: Vec<(String, String, Vec<Foto>)> = vec![];
    for p in all {
        let k = f(p.date);
        match out.last_mut().filter(|l| l.0 == k) {
            Some(l) => l.2.push(p),
            None => out.push((k, String::new(), vec![p])),
        }
    }
    folder_items(out)
}
pub fn pictures() -> Lijst {
    Lijst::new("afbeeldingenbibliotheek", vec![("play", "diavoorstelling weergeven", act(play_pictures))], vec![
        tab("mappen", Look::Photos, NO_PHOTO, || folder_items(folders().into_iter().map(|f| (f.name, if f.cloud { "Jottacloud".into() } else { String::new() }, f.items)).collect())),
        tab("labels", Look::Photos, NO_PHOTO, || by_time(|t| month(t).rsplit(' ').next().unwrap_or("").into())),
        tab("gemaakt op", Look::Photos, NO_PHOTO, || by_time(month)),
        tab("waardering", Look::Photos, "Je hebt nog geen foto's gewaardeerd. Druk bij een foto op 1 tot en met 5.", || {
            let mut l = vec![];
            for n in (1..=5u8).rev() {
                let v: Vec<Foto> = crate::slides::everything().into_iter().filter(|f| bieb::stars(&f.key) == n).collect();
                if !v.is_empty() {
                    l.push((count(n as usize, "ster", "sterren"), String::new(), v));
                }
            }
            folder_items(l)
        }),
        tab("diavoorstellingen", Look::Photos, NO_PHOTO, || {
            let mut l = crate::slides::everything();
            l.sort_by_key(|f| -f.date);
            let best: Vec<Foto> = l.iter().filter(|f| bieb::stars(&f.key) >= 4).cloned().collect();
            folder_items([("Alle afbeeldingen", l), ("Favoriete afbeeldingen", best)].into_iter().filter(|l| !l.1.is_empty()).map(|l| (l.0.to_string(), "Diavoorstelling".into(), l.1)).collect())
        }),
        tab("gedeeld", Look::Photos, "Log in bij Jottacloud via Taken > Instellingen om hier je foto's uit de cloud te zien.", || folder_items(folders().into_iter().filter(|f| f.cloud).map(|f| (f.name, "Jottacloud".into(), f.items)).collect())),
    ], &["foto", "jotta"])
}
/// Favorieten eerst; zijn die er niet, dan alles door elkaar.
pub fn play_pictures(x: &mut Ctx) {
    let all = crate::slides::everything();
    let best: Vec<Foto> = all.iter().filter(|f| bieb::stars(&f.key) >= 4).cloned().collect();
    let l = if best.is_empty() { all } else { best };
    if l.is_empty() {
        return x.say("Er staan nog geen foto's in je bibliotheek");
    }
    let l = crate::speler::mix_up(l.len()).into_iter().take(500).map(|i| l[i].clone()).collect();
    crate::slides::show(x, l, 0, true);
}
fn all_videos() -> Vec<Foto> {
    bieb::read(|b| b.videos.iter().cloned().chain(b.cloud.iter().flat_map(|f| f.items.iter().filter(|i| i.video).cloned())).collect())
}
fn video_items(l: Vec<Foto>) -> Vec<Item> {
    l.into_iter()
        .map(|f| {
            let size = if f.size > 1 << 30 { format!("{:.1} GB", f.size as f64 / (1u64 << 30) as f64) } else { format!("{} MB", (f.size >> 20).max(1)) };
            let (k, n) = (f.key.clone(), f.name.clone());
            Item::new(f.name, act(move |x| start(x, &n, "", &k))).sub(date(f.date), size).img(Some(f.key), "film")
        })
        .collect()
}
pub fn videos() -> Lijst {
    Lijst::new("video's", vec![("disc", "bestand afspelen", act(film::pick))], vec![
        tab("titel", Look::Photos, NO_PHOTO, || {
            let mut l = all_videos();
            l.sort_by_cached_key(|f| low(&f.name));
            video_items(l)
        }),
        tab("opnamedatum", Look::Photos, NO_PHOTO, || {
            let mut l = all_videos();
            l.sort_by_key(|f| -f.date);
            video_items(l)
        }),
    ], &["foto", "jotta"])
}
/// Afspelen, en eerst vragen of je verder wilt waar je was.
fn start(x: &mut Ctx, title: &str, sub: &str, key: &str) {
    let at = resume(key);
    if at < 30.0 {
        return film::play(x, title, sub, key, 0.0);
    }
    let (t, s, k) = (title.to_string(), sub.to_string(), key.to_string());
    let (t2, s2, k2) = (t.clone(), s.clone(), k.clone());
    x.push(Dialog::new("Verder kijken", format!("Je was gebleven bij {}.", clock(at)), vec![("Verdergaan", act(move |x| film::play(x, &t, &s, &k, at))), ("Vanaf het begin", act(move |x| film::play(x, &t2, &s2, &k2, 0.0)))], 0));
}

// ---- films en series ----
const NO_FILM: &str = "Er bevinden zich nog geen items in deze bibliotheek. Als u films wilt toevoegen, gaat u naar Taken > Instellingen > Tv en logt u in bij uw IPTV-aanbieder.";

/// Iets op een andere thread ophalen en later in het paneel zetten.
fn later<V: Send + 'static>(p: &mut Panel, get: impl FnOnce() -> V + Send + 'static, put: impl FnOnce(&mut Panel, V) + 'static) {
    let slot: Arc<Mutex<Option<V>>> = Arc::default();
    let s = slot.clone();
    std::thread::spawn(move || *s.lock().unwrap() = Some(get()));
    let mut put = Some(put);
    p.loading = true;
    p.more = Some(Box::new(move |p| {
        if let Some(v) = slot.lock().unwrap().take() {
            p.loading = false;
            if let Some(f) = put.take() {
                f(p, v)
            }
        }
    }));
}
fn rate(r: f32) -> String {
    if r > 0.0 { format!("★ {r:.1}") } else { String::new() }
}
pub fn movie(x: &mut Ctx, m: &Movie) {
    let year = if m.year > 0 { m.year.to_string() } else { String::new() };
    let info = [year, rate(m.rating)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("   ");
    let (t, i, u, id) = (m.name.clone(), info.clone(), m.url.clone(), m.id.clone());
    let fav = format!("film:{id}");
    let on = store::list("film_favorieten").contains(&fav);
    let mut p = Panel::new("film  acties", [&m.name, &info, ""], m.poster.clone(), "film").link("play", "film afspelen", move |x| start(x, &t, &i, &u)).link("star", if on { "uit favorieten halen" } else { "bij favorieten zetten" }, move |x| {
        let on = store::toggle("film_favorieten", &fav);
        bieb::change(|_| ());
        x.say(if on { "Staat bij je favorieten" } else { "Uit je favorieten gehaald" });
    });
    p.tall = true;
    p.stars = Some(format!("film:{}", m.id));
    later(&mut p, move || iptv::movie_info(&id), |p, v| {
        if let Some((plot, extra)) = v {
            p.body = plot;
            p.lines[2] = extra;
        }
    });
    x.push(p);
}
fn movie_items<'a>(l: impl Iterator<Item = &'a Movie>) -> Vec<Item> {
    l.map(|m| {
        let year = if m.year > 0 { m.year.to_string() } else { String::new() };
        let c = m.clone();
        Item::new(m.name.clone(), act(move |x| movie(x, &c))).sub([year, rate(m.rating)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("   "), "").img(m.poster.clone(), "film")
    })
    .collect()
}
fn cat_items(name: &'static str, cats: Vec<(String, String, usize)>, open: impl Fn(&str) -> Vec<Item> + Clone + 'static, look: Look) -> Vec<Item> {
    cats.into_iter()
        .filter(|c| c.2 > 0)
        .map(|(id, n, k)| {
            let (open, t) = (open.clone(), n.clone());
            Item::new(n, act(move |x| {
                let (open, id) = (open.clone(), id.clone());
                x.push(Lijst::new(&t.to_lowercase(), vec![], vec![tab("", look, NO_FILM, move || open(&id))], &["iptv"]))
            }))
            .sub(format!("{k} {name}"), "")
        })
        .collect()
}
fn counts(cats: &[(String, String)], of: impl Iterator<Item = String>) -> Vec<(String, String, usize)> {
    let mut m: std::collections::HashMap<String, usize> = Default::default();
    of.for_each(|c| *m.entry(c).or_default() += 1);
    cats.iter().map(|c| (c.0.clone(), c.1.clone(), m.get(&c.0).copied().unwrap_or(0))).collect()
}
fn favorite_movies() -> Lijst {
    fn cat() -> Arc<iptv::Catalog> {
        bieb::read(|b| b.catalog.clone())
    }
    Lijst::new("favorieten", vec![], vec![
        tab("", Look::Posters, "Je hebt nog geen favoriete films. Open een film en kies ‘bij favorieten zetten’.", || {
            let f = store::list("film_favorieten");
            movie_items(cat().movies.iter().filter(|m| f.contains(&format!("film:{}", m.id))))
        }),
    ], &["iptv"])
}
pub fn movies() -> Lijst {
    fn cat() -> Arc<iptv::Catalog> {
        bieb::read(|b| b.catalog.clone())
    }
    Lijst::new("films", vec![("search", "zoeken", act(|x| x.push(crate::forms::Search::new())))], vec![
        tab("titel", Look::Posters, NO_FILM, || {
            let c = cat();
            let mut l: Vec<&Movie> = c.movies.iter().collect();
            l.sort_by_cached_key(|m| low(&m.name));
            movie_items(l.into_iter())
        }),
        tab("genre", Look::Songs, NO_FILM, || cat_items("films", counts(&cat().movie_cats, cat().movies.iter().map(|m| m.cat.clone())), |id| movie_items(cat().movies.iter().filter(|m| m.cat == id)), Look::Posters)),
        tab("jaar", Look::Songs, NO_FILM, || {
            let c = cat();
            let mut y: BTreeMap<i32, usize> = BTreeMap::new();
            c.movies.iter().filter(|m| m.year > 0).for_each(|m| *y.entry(m.year).or_default() += 1);
            cat_items("films", y.into_iter().rev().map(|(y, n)| (y.to_string(), y.to_string(), n)).collect(), |id| movie_items(cat().movies.iter().filter(|m| m.year.to_string() == id)), Look::Posters)
        }),
        tab("classificatie", Look::Posters, NO_FILM, || {
            let c = cat();
            let mut l: Vec<&Movie> = c.movies.iter().filter(|m| m.rating > 0.0).collect();
            l.sort_by(|a, b| b.rating.total_cmp(&a.rating));
            movie_items(l.into_iter().take(300))
        }),
        tab("type", Look::Songs, NO_FILM, || {
            vec![
                Item::new("Favorieten", act(|x| x.push(favorite_movies()))),
                Item::new("Films", act(|x| x.push(movies()))),
                Item::new("Series", act(|x| x.push(shows()))),
            ]
        }),
        tab("toegevoegd op", Look::Posters, NO_FILM, || {
            let c = cat();
            let mut l: Vec<&Movie> = c.movies.iter().collect();
            l.sort_by_key(|m| -m.added);
            movie_items(l.into_iter().take(300))
        }),
    ], &["iptv"])
}

pub fn show(x: &mut Ctx, s: &Show) {
    let id = s.id.clone();
    let name = s.name.clone();
    let mut p = Panel::new("serie  acties", [&s.name, &rate(s.rating), ""], s.poster.clone(), "tv");
    p.tall = true;
    p.stars = Some(format!("serie:{id}"));
    p.body = s.plot.clone();
    later(&mut p, move || iptv::episodes(&id), move |p, v| match v {
        Ok(l) => {
            let mut season = -1;
            for e in l {
                if e.season != season {
                    season = e.season;
                    p.list.push(head(format!("SEIZOEN {season}")));
                }
                let (n, u) = (name.clone(), e.url.clone());
                let at = resume(&e.url);
                let t = format!("{}  {}", e.number, if e.title.is_empty() { format!("Aflevering {}", e.number) } else { e.title.clone() });
                let sub = format!("Seizoen {}, aflevering {}", e.season, e.number);
                p.list.push(line(t, if at > 0.0 { clock(at) } else { String::new() }, move |x| start(x, &n, &sub, &u)));
            }
        }
        Err(e) => p.body = format!("De afleveringen konden niet worden opgehaald: {e}."),
    });
    x.push(p);
}
fn show_items<'a>(l: impl Iterator<Item = &'a Show>) -> Vec<Item> {
    l.map(|s| {
        let c = s.clone();
        Item::new(s.name.clone(), act(move |x| show(x, &c))).sub(rate(s.rating), "").img(s.poster.clone(), "tv")
    })
    .collect()
}
pub fn shows() -> Lijst {
    fn cat() -> Arc<iptv::Catalog> {
        bieb::read(|b| b.catalog.clone())
    }
    Lijst::new("series", vec![("search", "zoeken", act(|x| x.push(crate::forms::Search::new())))], vec![
        tab("nieuw", Look::Posters, NO_FILM, || {
            let c = cat();
            let mut l: Vec<&Show> = c.shows.iter().collect();
            l.sort_by_key(|m| -m.updated);
            show_items(l.into_iter().take(300))
        }),
        tab("genres", Look::Songs, NO_FILM, || cat_items("series", counts(&cat().show_cats, cat().shows.iter().map(|m| m.cat.clone())), |id| show_items(cat().shows.iter().filter(|m| m.cat == id)), Look::Posters)),
        tab("titel", Look::Posters, NO_FILM, || {
            let c = cat();
            let mut l: Vec<&Show> = c.shows.iter().collect();
            l.sort_by_cached_key(|m| low(&m.name));
            show_items(l.into_iter())
        }),
    ], &["iptv"])
}

// ---- tv ----
pub fn channel(x: &mut Ctx, list: Rc<Vec<Channel>>, i: usize) {
    let c = list[i].clone();
    let id = c.id.clone();
    let fav = store::list("tv_favorieten").contains(&id);
    let (now_, next) = bieb::read(|b| (b.epg.at(&c.epg, now()).cloned(), b.epg.range(&c.epg, now(), now() + 86400).to_vec()));
    let l2 = list.clone();
    let mut p = Panel::new("zender  acties", [&c.name, &now_.as_ref().map(|p| p.title.clone()).unwrap_or_default(), &now_.as_ref().map(|p| format!("{} – {}", hm(p.start), hm(p.stop))).unwrap_or_default()], c.logo.clone(), "tv").link("play", "live kijken", move |x| film::watch(x, l2.clone(), i)).link("star", if fav { "uit favorieten halen" } else { "bij favorieten zetten" }, move |x| {
        let on = store::toggle("tv_favorieten", &id);
        bieb::change(|_| ());
        x.say(if on { "Staat bij je favorieten" } else { "Uit je favorieten gehaald" });
    });
    p.body = now_.map(|p| p.desc).unwrap_or_default();
    p.list = next
        .into_iter()
        .filter(|p| p.start > now())
        .map(|g| {
            let (c, t) = (c.clone(), format!("{}  {}", hm(g.start), g.title));
            line(t, "", move |x| crate::guide::program(x, &c, &g))
        })
        .collect();
    x.push(p);
}
fn channel_items(l: Vec<Channel>) -> Vec<Item> {
    let l = Rc::new(l);
    let t = now();
    l.iter()
        .enumerate()
        .map(|(i, c)| {
            let p = bieb::read(|b| b.epg.at(&c.epg, t).map(|p| (p.title.clone(), format!("{} – {}", hm(p.start), hm(p.stop))))).unwrap_or_default();
            let all = l.clone();
            let mut it = Item::new(c.name.clone(), act(move |x| channel(x, all.clone(), i))).sub(p.0, p.1).img(c.logo.clone(), "tv");
            it.logo = true;
            it
        })
        .collect()
}
const NO_TV: &str = "Er zijn nog geen zenders. Ga naar Taken > Instellingen > Tv en log in bij uw IPTV-aanbieder.";
pub fn channels() -> Lijst {
    fn cat() -> Arc<iptv::Catalog> {
        bieb::read(|b| b.catalog.clone())
    }
    let has = !store::list("tv_favorieten").is_empty();
    let mut l = Lijst::new("zenders", vec![("guide", "gids", act(crate::guide::open))], vec![
        tab("favorieten", Look::Photos, "Je hebt nog geen favoriete zenders. Open een zender en kies ‘bij favorieten zetten’.", || {
            let f = store::list("tv_favorieten");
            channel_items(cat().channels.iter().filter(|c| f.contains(&c.id)).cloned().collect())
        }),
        tab("groepen", Look::Songs, NO_TV, || cat_items("zenders", counts(&cat().live_cats, cat().channels.iter().map(|m| m.cat.clone())), |id| channel_items(cat().channels.iter().filter(|m| m.cat == id).cloned().collect()), Look::Photos)),
        tab("alle zenders", Look::Photos, NO_TV, || channel_items(cat().channels.clone())),
    ], &["iptv"]);
    if !has {
        l = l.open_tab(1);
    }
    l
}
pub fn recordings() -> Lijst {
    bieb::busy("opnamen", None);
    std::thread::spawn(bieb::scan_recordings);
    fn items(by_name: bool) -> Vec<Item> {
        let mut l = bieb::read(|b| b.recordings.clone());
        if by_name {
            l.sort_by_cached_key(|r| low(&r.title));
        }
        l.into_iter()
            .map(|r| {
                let p2 = r.clone();
                Item::new(r.title.clone(), act(move |x| recording(x, &p2))).sub(date(r.date), clock(r.dur)).img(Some(r.path), "tv")
            })
            .collect()
    }
    const NONE: &str = "Er zijn nog geen tv-programma's opgenomen. Kies een programma in de gids, of druk tijdens het kijken op de opnameknop.";
    Lijst::new("tv-opnamen", vec![("guide", "opname toevoegen", act(crate::guide::open))], vec![
        tab("datum opname", Look::Photos, NONE, || items(false)),
        tab("titel", Look::Photos, NONE, || items(true)),
        tab("oorspronkelijke uitzenddatum", Look::Photos, NONE, || items(false)),
        tab("gepland", Look::Songs, "Er staan geen opnamen gepland.", || {
            crate::opname::planned()
                .into_iter()
                .map(|p| {
                    let t = |k: &str| p[k].as_str().unwrap_or("").to_string();
                    let (s, e) = (p["start"].as_i64().unwrap_or(0), p["stop"].as_i64().unwrap_or(0));
                    let (url, name) = (t("url"), t("title"));
                    let n = name.clone();
                    Item::new(name, act(move |x| {
                        let u = url.clone();
                        x.push(Dialog::new("Opname annuleren", format!("Wil je “{n}” niet meer opnemen?"), vec![("Ja", act(move |_| crate::opname::cancel(&u, s))), ("Nee", act(|_| ()))], 1))
                    }))
                    .sub(format!("{}   {}   {} – {}", t("channel"), date(s), hm(s), hm(e)), "")
                })
                .collect()
        }),
    ], &["opnamen"])
}
fn recording(x: &mut Ctx, r: &bieb::Recording) {
    let (t, p, q, n) = (r.title.clone(), r.path.clone(), r.path.clone(), r.title.clone());
    x.push(Panel::new("opname  acties", [&r.title, &date(r.date), &clock(r.dur)], Some(r.path.clone()), "tv").link("play", "afspelen", move |x| start(x, &t, "Tv-opname", &p)).link("close", "verwijderen", move |x| {
        let q = q.clone();
        x.push(Dialog::new("Verwijderen", format!("“{n}” wordt voorgoed verwijderd."), vec![("Verwijderen", act(move |x| {
            match std::fs::remove_file(&q) {
                Ok(_) => x.say("De opname is verwijderd"),
                Err(e) => x.say(format!("Verwijderen lukte niet: {e}")),
            }
            x.back();
            std::thread::spawn(bieb::scan_recordings);
        })), ("Annuleren", act(|_| ()))], 1))
    }));
}

pub fn extras() -> Lijst {
    fn items(by_use: bool) -> Vec<Item> {
        let all: [(&str, &str, &'static str, fn(&mut Ctx)); 6] = [
            ("Fotowand", "Al je foto's drijven voorbij", "tiles", crate::slides::wall),
            ("Internetradio", "Nederlandse zenders en de rest van de wereld", "radio", |x| x.push(radio())),
            ("Jottacloud", "Je foto's en video's uit de cloud", "cloud", |x| x.push(crate::forms::jotta())),
            ("Spotify", "Je muziek en afspeellijsten", "note", |x| x.push(crate::forms::spotify())),
            ("Tv en films", "Inloggen bij je IPTV-aanbieder", "tv", |x| x.push(crate::forms::tv_setup())),
            ("Weer", "Het weer voor vandaag en de komende dagen", "sun", |x| x.push(crate::forms::Weather::new())),
        ];
        let used = store::get("extra_gebruikt");
        let n = |k: &str| used.get(k).and_then(|v| v.as_u64()).unwrap_or(0);
        let mut l = all.to_vec();
        if by_use {
            l.sort_by_key(|e| std::cmp::Reverse(n(e.0)));
        }
        l.into_iter()
            .map(|(name, s, i, f)| {
                let mut t = Item::new(name, act(move |x| {
                    let mut v = store::get("extra_gebruikt");
                    if !v.is_object() {
                        v = serde_json::json!({});
                    }
                    v[name] = serde_json::json!(v[name].as_u64().unwrap_or(0) + 1);
                    store::set("extra_gebruikt", v);
                    f(x)
                }))
                .sub(s, "");
                t.icon = i;
                t.logo = true;
                t
            })
            .collect()
    }
    const NONE: &str = "Er zijn geen extra's beschikbaar.";
    Lijst::new("extra's", vec![("list", "extra's beheren", act(|x| x.push(crate::forms::settings())))], vec![tab("naam", Look::Photos, NONE, || items(false)), tab("datum toegevoegd", Look::Photos, NONE, || items(false)), tab("meest gebruikt", Look::Photos, NONE, || items(true))], &[])
}
