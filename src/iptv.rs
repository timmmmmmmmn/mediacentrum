//! De IPTIMTV-engine, overgezet van Kotlin: Xtream, M3U, de programmagids en je IPTIMTV-account.

use crate::bieb::{busy, change, fail};
use crate::{net, store};
use quick_xml::events::Event;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read};
use std::sync::Arc;

#[derive(Clone, Default)]
pub struct Channel {
    pub id: String,
    pub name: String,
    pub logo: Option<String>,
    pub cat: String,
    pub url: String,
    pub epg: String,
    pub archive: i32,
}
#[derive(Clone, Default)]
pub struct Movie {
    pub id: String,
    pub name: String,
    pub poster: Option<String>,
    pub cat: String,
    pub url: String,
    pub rating: f32,
    pub added: i64,
    pub year: i32,
}
#[derive(Clone, Default)]
pub struct Show {
    pub id: String,
    pub name: String,
    pub poster: Option<String>,
    pub cat: String,
    pub plot: String,
    pub rating: f32,
    pub updated: i64,
}
#[derive(Clone, Default)]
pub struct Episode {
    pub season: i32,
    pub number: i32,
    pub title: String,
    pub url: String,
    pub plot: String,
    pub image: Option<String>,
}
#[derive(Default)]
pub struct Catalog {
    pub live_cats: Vec<(String, String)>,
    pub channels: Vec<Channel>,
    pub movie_cats: Vec<(String, String)>,
    pub movies: Vec<Movie>,
    pub show_cats: Vec<(String, String)>,
    pub shows: Vec<Show>,
}
#[derive(Clone, Default)]
pub struct Program {
    pub start: i64,
    pub stop: i64,
    pub title: String,
    pub desc: String,
}
#[derive(Default)]
pub struct Epg(pub HashMap<String, Vec<Program>>);
impl Epg {
    pub fn at(&self, ch: &str, t: i64) -> Option<&Program> {
        let l = self.0.get(ch)?;
        let i = l.partition_point(|p| p.stop <= t);
        l.get(i).filter(|p| p.start <= t)
    }
    pub fn range(&self, ch: &str, from: i64, to: i64) -> &[Program] {
        let Some(l) = self.0.get(ch) else { return &[] };
        let a = l.partition_point(|p| p.stop <= from);
        let b = l.partition_point(|p| p.start < to);
        &l[a..b.max(a)]
    }
}

pub fn profile() -> Option<Value> {
    let l = store::get("iptv");
    l.as_array()?.first().cloned()
}

fn normalize(s: &str) -> String {
    let mut s = s.trim().trim_end_matches('/').to_string();
    if !s.starts_with("http://") && !s.starts_with("https://") {
        s = format!("http://{s}");
    }
    for x in ["/player_api.php", "/get.php", "/c"] {
        if let Some(t) = s.strip_suffix(x) {
            s = t.into();
        }
    }
    s.trim_end_matches('/').into()
}
fn f<'a>(p: &'a Value, k: &str) -> &'a str {
    p[k].as_str().unwrap_or("")
}
fn api(p: &Value, action: &str) -> String {
    let a = if action.is_empty() { String::new() } else { format!("&action={action}") };
    format!("{}/player_api.php?username={}&password={}{a}", f(p, "server"), net::enc(f(p, "username")), net::enc(f(p, "password")))
}

/// Inloggen bij een aanbieder; bewaart de login als hij klopt.
pub fn login_xtream(server: &str, user: &str, pass: &str) -> Result<(), String> {
    let p = json!({ "id": "eigen", "type": "XTREAM", "server": normalize(server), "username": user.trim(), "password": pass, "liveFormat": "ts" });
    let o = net::json(&api(&p, ""), "")?;
    let i = o.get("user_info").ok_or("De server gaf geen geldig antwoord")?;
    if s(i, "auth") != "1" {
        return Err("Gebruikersnaam of wachtwoord klopt niet".into());
    }
    let st = s(i, "status");
    if !st.is_empty() && !st.eq_ignore_ascii_case("active") {
        return Err(format!("Het abonnement is niet actief ({st})"));
    }
    store::set("iptv", json!([p]));
    Ok(())
}
pub fn login_m3u(url: &str) -> Result<(), String> {
    let u = url.trim();
    if !u.starts_with("http") && !std::path::Path::new(u).exists() {
        return Err("Vul een webadres of een bestand in".into());
    }
    store::set("iptv", json!([{ "id": "eigen", "type": "M3U", "m3uUrl": u }]));
    Ok(())
}
/// Je IPTIMTV-account: haalt de logins en favorieten op die daar bewaard zijn.
pub fn login_account(user: &str, pass: &str) -> Result<(), String> {
    const B: &str = "https://iptv.timvanbergen.nl/api";
    let r = net::AGENT.post(&format!("{B}/login")).send_json(json!({ "username": user.trim(), "password": pass, "device": "Mediacentrum" }));
    let o: Value = match r {
        Ok(r) => r.into_json().map_err(|e| e.to_string())?,
        Err(ureq::Error::Status(_, r)) => {
            let e: Value = r.into_json().unwrap_or_default();
            return Err(e["error"].as_str().unwrap_or("Inloggen lukte niet").into());
        }
        Err(e) => return Err(net::why(e)),
    };
    let token = o["token"].as_str().ok_or("Inloggen lukte niet")?;
    let sync = net::json(&format!("{B}/sync"), token)?;
    let items = sync["items"].as_array().cloned().unwrap_or_default();
    let profiles = items.iter().find(|i| i["key"] == "profiles").map(|i| i["value"].clone()).filter(|v| v.as_array().is_some_and(|a| !a.is_empty())).ok_or("In dit account staat nog geen tv-abonnement")?;
    if let Some(u) = items.iter().find(|i| i["key"] == format!("user:{}", s(&profiles[0], "id"))) {
        if let Some(a) = u["value"]["favorites"].as_array() {
            store::set("tv_favorieten", json!(a));
        }
    }
    store::set("iptv", profiles);
    Ok(())
}

/// Velden komen soms als tekst en soms als getal.
fn s(m: &Value, k: &str) -> String {
    match &m[k] {
        Value::String(s) => s.trim().into(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => (if *b { "1" } else { "0" }).into(),
        _ => String::new(),
    }
}
fn opt(x: String) -> Option<String> {
    (x.starts_with("http")).then_some(x)
}
fn year_of(n: &str) -> i32 {
    let b: Vec<char> = n.chars().collect();
    (0..b.len().saturating_sub(3)).rev().find_map(|i| b[i..i + 4].iter().collect::<String>().parse::<i32>().ok().filter(|y| (1920..2035).contains(y))).unwrap_or(0)
}

/// Uit het bewaarde bestand, of vers ophalen als dat ouder is dan `hours`.
fn cached(name: &str, url: &str, hours: u64, force: bool) -> Result<Vec<u8>, String> {
    let p = store::sub("iptv").join(name);
    let fresh = p.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|e| e.as_secs() < hours * 3600);
    if fresh && !force {
        if let Ok(d) = std::fs::read(&p) {
            return Ok(d);
        }
    }
    let d = if url.starts_with("http") { net::bytes(url, "", 600 << 20) } else { std::fs::read(url).map_err(|e| e.to_string()) };
    match d {
        Ok(d) => {
            store::write_private(&p, &d);
            Ok(d)
        }
        // Niet te bereiken: dan maar de vorige lijst.
        Err(e) => std::fs::read(&p).map_err(|_| e),
    }
}

fn load_xtream(p: &Value, force: bool) -> Result<Catalog, String> {
    let names = ["get_live_categories", "get_live_streams", "get_vod_categories", "get_vod_streams", "get_series_categories", "get_series"];
    let got: Vec<Result<Vec<Value>, String>> = std::thread::scope(|sc| {
        let h: Vec<_> = names.iter().map(|n| sc.spawn(move || cached(&format!("{n}.json"), &api(p, n), 12, force).and_then(|d| serde_json::from_slice(&d).map_err(|_| "de aanbieder gaf geen geldige lijst".to_string())))).collect();
        h.into_iter().map(|h| h.join().unwrap_or(Err("mislukt".into()))).collect()
    });
    if let (Err(e), Err(_)) = (&got[1], &got[3]) {
        return Err(e.clone());
    }
    let l: Vec<Vec<Value>> = got.into_iter().map(|r| r.unwrap_or_default()).collect();
    let (srv, u, w) = (f(p, "server"), f(p, "username"), f(p, "password"));
    let cats = |l: &[Value]| l.iter().map(|m| (s(m, "category_id"), s(m, "category_name"))).collect::<Vec<_>>();
    let fmt = Some(f(p, "liveFormat")).filter(|x| !x.is_empty()).unwrap_or("ts");
    Ok(Catalog {
        live_cats: cats(&l[0]),
        channels: l[1]
            .iter()
            .map(|m| {
                let id = s(m, "stream_id");
                Channel { url: format!("{srv}/live/{u}/{w}/{id}.{fmt}"), name: s(m, "name"), logo: opt(s(m, "stream_icon")), cat: s(m, "category_id"), epg: s(m, "epg_channel_id").to_lowercase(), archive: if s(m, "tv_archive") == "1" { s(m, "tv_archive_duration").parse().unwrap_or(1) } else { 0 }, id }
            })
            .collect(),
        movie_cats: cats(&l[2]),
        movies: l[3]
            .iter()
            .map(|m| {
                let (id, ext, name) = (s(m, "stream_id"), s(m, "container_extension"), s(m, "name"));
                Movie { url: format!("{srv}/movie/{u}/{w}/{id}.{}", if ext.is_empty() { "mp4" } else { &ext }), poster: opt(s(m, "stream_icon")), cat: s(m, "category_id"), rating: s(m, "rating").parse().unwrap_or(0.0), added: s(m, "added").parse().unwrap_or(0), year: year_of(&name), name, id }
            })
            .collect(),
        show_cats: cats(&l[4]),
        shows: l[5].iter().map(|m| Show { id: s(m, "series_id"), name: s(m, "name"), poster: opt(s(m, "cover")), cat: s(m, "category_id"), plot: s(m, "plot"), rating: s(m, "rating").parse().unwrap_or(0.0), updated: s(m, "last_modified").parse().unwrap_or(0) }).collect(),
    })
}

fn attrs(l: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut rest = l;
    while let Some(i) = rest.find("=\"") {
        let k = rest[..i].rsplit([' ', ',', ':']).next().unwrap_or("").to_string();
        let t = &rest[i + 2..];
        let Some(j) = t.find('"') else { break };
        out.insert(k, t[..j].to_string());
        rest = &t[j + 1..];
    }
    out
}

pub fn parse_m3u(text: &str) -> (Catalog, String) {
    let mut c = Catalog::default();
    let (mut epg, mut a, mut title) = (String::new(), HashMap::new(), String::new());
    let (mut seen_l, mut seen_m) = (HashSet::new(), HashSet::new());
    for line in text.lines().map(str::trim) {
        if line.starts_with("#EXTM3U") {
            let h = attrs(line);
            epg = h.get("url-tvg").or(h.get("x-tvg-url")).and_then(|x| x.split(',').next()).unwrap_or("").trim().into();
        } else if line.starts_with("#EXTINF") {
            a = attrs(line);
            title = line.rsplit_once("\",").or_else(|| line.split_once(',')).map(|x| x.1.trim().to_string()).unwrap_or_default();
            if title.is_empty() {
                title = a.get("tvg-name").cloned().unwrap_or_default();
            }
        } else if let Some(g) = line.strip_prefix("#EXTGRP:") {
            a.entry("group-title".into()).or_insert(g.trim().into());
        } else if !line.is_empty() && !line.starts_with('#') {
            let group = a.get("group-title").filter(|g| !g.is_empty()).cloned().unwrap_or("Overig".into());
            let logo = a.get("tvg-logo").cloned().and_then(opt);
            let path = line.split('?').next().unwrap_or("").to_lowercase();
            if line.contains("/movie/") || line.contains("/series/") || [".mp4", ".mkv", ".avi"].iter().any(|e| path.ends_with(e)) {
                if seen_m.insert(group.clone()) {
                    c.movie_cats.push((group.clone(), group.clone()));
                }
                c.movies.push(Movie { id: line.into(), year: year_of(&title), name: title.clone(), poster: logo, cat: group, url: line.into(), added: c.movies.len() as i64, rating: 0.0 });
            } else {
                if seen_l.insert(group.clone()) {
                    c.live_cats.push((group.clone(), group.clone()));
                }
                let e = a.get("tvg-id").filter(|x| !x.is_empty()).unwrap_or(&title).to_lowercase();
                c.channels.push(Channel { id: line.into(), name: title.clone(), logo, cat: group, url: line.into(), epg: e, archive: 0 });
            }
            a.clear();
            title.clear();
        }
    }
    (c, epg)
}

/// XMLTV-tijd: "20261031203000 +0100".
fn xml_time(s: &str) -> i64 {
    let Some(d) = s.get(..14).and_then(|d| chrono::NaiveDateTime::parse_from_str(d, "%Y%m%d%H%M%S").ok()) else { return 0 };
    let tz = s.get(14..).unwrap_or("").trim();
    let off = if tz.len() >= 5 && tz.is_ascii() {
        let v = tz[1..3].parse::<i64>().unwrap_or(0) * 3600 + tz[3..5].parse::<i64>().unwrap_or(0) * 60;
        if tz.starts_with('-') { -v } else { v }
    } else {
        0
    };
    d.and_utc().timestamp() - off
}

pub fn parse_epg(input: impl BufRead, wanted: &HashSet<&str>) -> Epg {
    let now = chrono::Utc::now().timestamp();
    let (from, until) = (now - 3 * 3600, now + 3 * 86400);
    let mut r = quick_xml::Reader::from_reader(input);
    r.config_mut().check_end_names = false;
    let (mut buf, mut out) = (vec![], HashMap::<String, Vec<Program>>::new());
    let (mut cur, mut ch, mut field) = (None::<Program>, String::new(), 0);
    loop {
        match r.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => match e.name().as_ref() {
                b"programme" => {
                    let (mut a, mut z) = (0, 0);
                    ch.clear();
                    for x in e.attributes().flatten() {
                        let v = x.unescape_value().unwrap_or_default();
                        match x.key.as_ref() {
                            b"start" => a = xml_time(&v),
                            b"stop" => z = xml_time(&v),
                            b"channel" => ch = v.to_lowercase(),
                            _ => {}
                        }
                    }
                    cur = (wanted.contains(ch.as_str()) && z > from && a < until).then(|| Program { start: a, stop: z, ..Default::default() });
                }
                b"title" if cur.as_ref().is_some_and(|c| c.title.is_empty()) => field = 1,
                b"desc" if cur.as_ref().is_some_and(|c| c.desc.is_empty()) => field = 2,
                _ => field = 0,
            },
            Ok(Event::Text(t)) if field > 0 => {
                let t = t.decode().unwrap_or_default();
                if let Some(c) = &mut cur {
                    if field == 1 { c.title.push_str(&t) } else { c.desc.push_str(&t) }
                }
            }
            Ok(Event::CData(t)) if field > 0 => {
                if let Some(c) = &mut cur {
                    let t = String::from_utf8_lossy(&t);
                    if field == 1 { c.title.push_str(&t) } else { c.desc.push_str(&t) }
                }
            }
            Ok(Event::GeneralRef(g)) if field > 0 => {
                let t = match g.resolve_char_ref() {
                    Ok(Some(c)) => c,
                    _ => match g.as_ref() { b"amp" => '&', b"lt" => '<', b"gt" => '>', b"quot" => '"', b"apos" => '\'', _ => ' ' },
                };
                if let Some(c) = &mut cur {
                    if field == 1 { c.title.push(t) } else { c.desc.push(t) }
                }
            }
            Ok(Event::End(e)) => {
                field = 0;
                if e.name().as_ref() == b"programme" {
                    if let Some(mut c) = cur.take().filter(|c| !c.title.trim().is_empty()) {
                        c.title = c.title.trim().into();
                        c.desc = c.desc.trim().into();
                        out.entry(ch.clone()).or_default().push(c);
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    for l in out.values_mut() {
        l.sort_by_key(|p| p.start);
        l.dedup_by_key(|p| p.start);
    }
    Epg(out)
}

/// Zenders, films en gids inlezen; `force` haalt alles opnieuw op.
pub fn load(force: bool) {
    let Some(p) = profile() else {
        return change(|b| {
            b.catalog = Default::default();
            b.epg = Default::default();
        });
    };
    std::thread::spawn(move || {
        busy("iptv", Some("Zenders en films worden opgehaald"));
        let xtream = f(&p, "type") != "M3U";
        let got = if xtream { load_xtream(&p, force).map(|c| (c, String::new())) } else { cached("lijst.m3u", f(&p, "m3uUrl"), 12, force).map(|d| parse_m3u(&String::from_utf8_lossy(&d))) };
        let (c, mut epg) = match got {
            Ok(x) => x,
            Err(e) => return fail("iptv", e),
        };
        let c = Arc::new(c);
        change(|b| b.catalog = c.clone());
        busy("iptv", None);
        if !f(&p, "epgUrl").is_empty() {
            epg = f(&p, "epgUrl").into();
        } else if xtream {
            epg = format!("{}/xmltv.php?username={}&password={}", f(&p, "server"), net::enc(f(&p, "username")), net::enc(f(&p, "password")));
        }
        if epg.is_empty() {
            return;
        }
        busy("gids", Some("De gids wordt opgehaald"));
        match cached("gids.xml", &epg, 8, force) {
            Ok(d) => {
                let wanted: HashSet<&str> = c.channels.iter().map(|c| c.epg.as_str()).filter(|e| !e.is_empty()).collect();
                let r: Box<dyn Read> = if d.starts_with(&[0x1f, 0x8b]) { Box::new(flate2::read::MultiGzDecoder::new(&d[..])) } else { Box::new(&d[..]) };
                let e = Arc::new(parse_epg(BufReader::with_capacity(1 << 16, r), &wanted));
                change(|b| b.epg = e);
                busy("gids", None);
            }
            Err(e) => fail("gids", e),
        }
    });
}

pub fn episodes(id: &str) -> Result<Vec<Episode>, String> {
    let p = profile().ok_or("geen login")?;
    let o = net::json(&format!("{}&series_id={}", api(&p, "get_series_info"), net::enc(id)), "")?;
    let mut out = vec![];
    let mut add = |e: &Value, season: i32| {
        let (id, ext) = (s(e, "id"), s(e, "container_extension"));
        if id.is_empty() {
            return;
        }
        let i = &e["info"];
        out.push(Episode {
            season: s(e, "season").parse().unwrap_or(season),
            number: s(e, "episode_num").parse().unwrap_or(0),
            title: s(e, "title"),
            url: format!("{}/series/{}/{}/{id}.{}", f(&p, "server"), f(&p, "username"), f(&p, "password"), if ext.is_empty() { "mp4" } else { &ext }),
            plot: s(i, "plot"),
            image: opt(s(i, "movie_image")),
        });
    };
    match &o["episodes"] {
        Value::Object(m) => m.iter().for_each(|(k, l)| l.as_array().into_iter().flatten().for_each(|e| add(e, k.parse().unwrap_or(0)))),
        Value::Array(l) => l.iter().enumerate().for_each(|(i, x)| match x {
            Value::Array(l) => l.iter().for_each(|e| add(e, i as i32 + 1)),
            e => add(e, 0),
        }),
        _ => {}
    }
    out.sort_by_key(|e| (e.season, e.number));
    Ok(out)
}
pub fn movie_info(id: &str) -> Option<(String, String)> {
    let p = profile()?;
    let o = net::json(&format!("{}&vod_id={}", api(&p, "get_vod_info"), net::enc(id)), "").ok()?;
    let i = &o["info"];
    let extra = [s(i, "genre"), s(i, "duration"), s(i, "releasedate")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("   ");
    Some((s(i, "plot"), extra))
}
/// Een programma terugkijken dat al geweest is.
pub fn catchup(c: &Channel, start: i64, stop: i64) -> Option<String> {
    let p = profile()?;
    use chrono::TimeZone;
    let at = chrono::Local.timestamp_opt(start, 0).single()?.format("%Y-%m-%d:%H-%M");
    Some(format!("{}/timeshift/{}/{}/{}/{at}/{}.ts", f(&p, "server"), f(&p, "username"), f(&p, "password"), ((stop - start) / 60).max(1), c.id))
}
