//! Spotify: inloggen via de browser, afspelen met librespot en je bibliotheek ophalen.
//! (Zelfde aanpak als Spokoe, maar met een eigen login en het geluid door de uitgang van deze app.)

use crate::audio::Audio;
use crate::av::Resampler;
use crate::bieb::{self, Playlist, T, Track, busy, change, fail};
use crate::{net, store};
use librespot::core::authentication::Credentials;
use librespot::core::cache::Cache;
use librespot::core::config::SessionConfig;
use librespot::core::session::Session;
use librespot::core::{SpotifyId, SpotifyUri};
use librespot::metadata::{Metadata, Playlist as SpPlaylist};
use librespot::playback::audio_backend::{Sink, SinkResult};
use librespot::playback::config::{Bitrate, PlayerConfig};
use librespot::playback::convert::Converter;
use librespot::playback::decoder::AudioPacket;
use librespot::playback::mixer::NoOpVolume;
use librespot::playback::player::{Player, PlayerEvent};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

const CLIENT: &str = "65b708073fc0480ea92a077233ca87bd";

pub enum Cmd {
    Login,
    Logout,
    Load(String, f64),
    /// Hetzelfde nummer nog eens, met een nieuwe verbinding.
    Again,
    Preload(String),
    Play,
    Pause,
    Stop,
    Seek(f64),
    Refresh(bool),
    OpenPlaylist(String),
    Search(String),
    Connect,
}

#[derive(Default)]
pub struct State {
    pub user: Option<String>,
    pub busy: bool,
    pub error: Option<String>,
    pub playing: bool,
    pub loading: bool,
    pub at: Option<(Instant, f64)>,
    pub ended: bool,
    pub failed: bool,
    /// Waarom iets niet speelt, in gewone taal.
    pub why: Option<String>,
    /// Het account heeft geen Premium.
    pub free: bool,
    /// Wat er nu geladen is, en hoe vaak dat al opnieuw is geprobeerd.
    now: String,
    again: u32,
    pub found: Option<(String, Vec<T>)>,
}
static TX: OnceLock<UnboundedSender<Cmd>> = OnceLock::new();
static STATE: Mutex<Option<State>> = Mutex::new(None);
static OWNER: AtomicU64 = AtomicU64::new(0);
static GOING: AtomicBool = AtomicBool::new(false);

pub fn state<X>(f: impl FnOnce(&mut State) -> X) -> X {
    f(STATE.lock().unwrap().get_or_insert_with(State::default))
}
pub fn send(c: Cmd) {
    if let Some(t) = TX.get() {
        let _ = t.send(c);
    }
}
pub fn known() -> bool {
    store::dir().join("spotify/credentials.json").exists()
}

pub const FREE: &str = "Dit Spotify-account heeft geen Premium. Zonder Premium kan het Mediacentrum geen Spotify afspelen.";

/// Meldingen van librespot, om te kunnen zeggen waaróm iets niet speelt.
pub fn heard(t: &str) {
    if t.contains("librespot does not support") {
        state(|s| {
            s.free = true;
            s.error = Some(FREE.into());
            s.why = Some(FREE.into());
            s.failed = true;
        });
        // Hierna zou librespot het hele programma afsluiten. Alleen deze taak laten stoppen.
        panic!("geen Premium");
    }
    let w = if t.contains("Unable to load key") {
        "Spotify geeft de sleutel voor dit nummer niet aan dit account."
    } else if t.contains("Track is unavailable") || t.contains("is not available") || t.contains("no alternatives") {
        "Dit nummer is niet beschikbaar in jouw land."
    } else if t.contains("Unable to load audio item") || t.contains("Unable to load encrypted file") {
        "Het nummer kon niet worden opgehaald bij Spotify."
    } else {
        return;
    };
    state(|s| s.why = Some(w.into()));
}

/// Geeft het geluid door aan onze eigen uitgang.
struct Tap {
    audio: Arc<Audio>,
    rs: Resampler,
    buf: Vec<f32>,
}
impl Sink for Tap {
    fn write(&mut self, p: AudioPacket, _: &mut Converter) -> SinkResult<()> {
        let AudioPacket::Samples(s) = p else { return Ok(()) };
        let id = OWNER.load(Relaxed);
        self.buf.clear();
        self.buf.extend(s.iter().map(|x| *x as f32));
        let out = if self.audio.rate == 44100 { &self.buf[..] } else { self.rs.run(&self.buf) };
        self.audio.push(id, out, None);
        // Niet verder vooruit lezen dan een halve seconde.
        while self.audio.owns(id) && id == OWNER.load(Relaxed) && self.audio.ahead() > 0.5 && GOING.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }
}

struct Live {
    session: Session,
    player: Arc<Player>,
}

pub fn start(audio: Arc<Audio>) {
    let (tx, mut rx) = unbounded_channel();
    let _ = TX.set(tx);
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("tokio");
        rt.block_on(async move {
            let mut live: Option<Live> = None;
            if known() {
                live = connect(&audio, false).await;
            }
            while let Some(c) = rx.recv().await {
                match c {
                    Cmd::Login => {
                        if let Some(l) = connect(&audio, true).await {
                            live = Some(l);
                        }
                    }
                    Cmd::Connect => {
                        if live.as_ref().is_none_or(|l| l.session.is_invalid()) && known() {
                            live = connect(&audio, false).await;
                        }
                    }
                    Cmd::Logout => {
                        if let Some(l) = live.take() {
                            l.player.stop();
                            l.session.shutdown();
                        }
                        let _ = std::fs::remove_dir_all(store::dir().join("spotify"));
                        let _ = std::fs::remove_file(store::dir().join("spotify.json"));
                        state(|s| *s = State::default());
                        change(|b| {
                            b.spotify.clear();
                            b.playlists.clear();
                        });
                    }
                    c @ (Cmd::Load(..) | Cmd::Again) => {
                        let (uri, at) = match c {
                            Cmd::Load(uri, at) => {
                                state(|s| {
                                    s.now = uri.clone();
                                    s.again = 0;
                                    s.why = None;
                                });
                                (uri, at)
                            }
                            _ => {
                                if let Some(l) = live.take() {
                                    l.player.stop();
                                    l.session.shutdown();
                                }
                                let u = state(|s| s.now.clone());
                                if u.is_empty() {
                                    continue;
                                }
                                (u, 0.0)
                            }
                        };
                        // De verbinding valt na een tijd stilte soms weg: rustig een paar keer opnieuw.
                        for n in 0..4u64 {
                            if live.as_ref().is_some_and(|l| !l.session.is_invalid()) || state(|s| s.free) || !known() {
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(700 * n)).await;
                            live = connect(&audio, false).await;
                        }
                        if state(|s| s.free) {
                            live = None;
                        }
                        match (&live, SpotifyUri::from_uri(&uri)) {
                            (Some(l), Ok(u)) => {
                                OWNER.store(audio.take(), Relaxed);
                                GOING.store(true, Relaxed);
                                state(|s| {
                                    s.loading = true;
                                    s.ended = false;
                                    s.failed = false;
                                    s.playing = true;
                                    s.at = None;
                                });
                                l.player.load(u, true, (at * 1000.0) as u32);
                            }
                            _ => state(|s| {
                                s.why = Some(if s.free { FREE.into() } else if !known() { "Je bent niet ingelogd bij Spotify.".into() } else { format!("Er is geen verbinding met Spotify ({}).", s.error.as_deref().unwrap_or("onbekende fout")) });
                                s.failed = true;
                            }),
                        }
                    }
                    Cmd::Preload(uri) => {
                        if let (Some(l), Ok(u)) = (&live, SpotifyUri::from_uri(&uri)) {
                            l.player.preload(u);
                        }
                    }
                    Cmd::Play => {
                        GOING.store(true, Relaxed);
                        audio.pause(false);
                        if let Some(l) = &live {
                            l.player.play()
                        }
                    }
                    Cmd::Pause => {
                        audio.pause(true);
                        GOING.store(false, Relaxed);
                        if let Some(l) = &live {
                            l.player.pause()
                        }
                    }
                    Cmd::Stop => {
                        state(|s| s.now.clear());
                        GOING.store(false, Relaxed);
                        if audio.owns(OWNER.load(Relaxed)) {
                            audio.flush();
                        }
                        if let Some(l) = &live {
                            l.player.stop()
                        }
                    }
                    Cmd::Seek(t) => {
                        audio.flush();
                        state(|s| s.at = Some((Instant::now(), t)));
                        if let Some(l) = &live {
                            l.player.seek((t * 1000.0) as u32)
                        }
                    }
                    Cmd::Refresh(force) => {
                        if let Some(l) = &live {
                            tokio::spawn(library(l.session.clone(), force));
                        }
                    }
                    Cmd::OpenPlaylist(id) => {
                        if let Some(l) = &live {
                            tokio::spawn(open_playlist(l.session.clone(), id));
                        }
                    }
                    Cmd::Search(q) => {
                        if let Some(l) = &live {
                            let s = l.session.clone();
                            tokio::spawn(async move {
                                if let Ok(l) = crate::spotbieb::search(&s, &q).await {
                                    state(|s| s.found = Some((q, l)));
                                    return change(|_| ());
                                }
                                let Some(t) = token(&s).await else { return };
                                let u = format!("https://api.spotify.com/v1/search?type=track&limit=10&q={}", net::enc(&q));
                                let v = tokio::task::spawn_blocking(move || web(&u, &t)).await.unwrap_or(Err(String::new())).unwrap_or_default();
                                let l = v["tracks"]["items"].as_array().map(|a| a.iter().filter_map(|t| track(t, 0)).collect()).unwrap_or_default();
                                state(|s| s.found = Some((q, l)));
                                change(|_| ());
                            });
                        }
                    }
                }
            }
        });
    });
}

async fn connect(audio: &Arc<Audio>, browser: bool) -> Option<Live> {
    state(|s| {
        s.busy = true;
        s.free = false;
        s.error = None;
    });
    change(|_| ());
    let r = try_connect(audio, browser).await;
    let out = match r {
        Ok(l) => {
            let u = l.session.username();
            state(|s| {
                s.busy = false;
                s.user = Some(u);
            });
            tokio::spawn(library(l.session.clone(), browser));
            Some(l)
        }
        Err(e) => {
            state(|s| {
                s.busy = false;
                s.error = Some(e);
            });
            None
        }
    };
    change(|_| ());
    out
}

async fn try_connect(audio: &Arc<Audio>, browser: bool) -> Result<Live, String> {
    let dir = store::sub("spotify");
    let cache = Cache::new(Some(&dir), None, Some(&dir.join("audio")), Some(1 << 30)).map_err(|e| e.to_string())?;
    let cred = match cache.credentials() {
        Some(c) if !browser => c,
        _ => {
            let t = tokio::task::spawn_blocking(|| {
                librespot_oauth::OAuthClientBuilder::new(CLIENT, "http://127.0.0.1:8898/login", vec!["streaming"])
                    .open_in_browser()
                    .with_custom_message("Ingelogd! Je kunt dit tabblad sluiten en teruggaan naar het Mediacentrum.")
                    .build()
                    .and_then(|c| c.get_access_token())
            })
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
            Credentials::with_access_token(t.access_token)
        }
    };
    let cfg = SessionConfig { client_id: CLIENT.into(), ..Default::default() };
    let session = Session::new(cfg, Some(cache));
    tokio::time::timeout(Duration::from_secs(25), session.connect(cred, true)).await.map_err(|_| "Spotify antwoordt niet".to_string())?.map_err(|e| e.to_string())?;
    let pc = PlayerConfig { bitrate: Bitrate::Bitrate320, normalisation: true, position_update_interval: Some(Duration::from_secs(2)), ..Default::default() };
    let a = audio.clone();
    let player = Player::new(pc, session.clone(), Box::new(NoOpVolume), move || Box::new(Tap { rs: Resampler::new(44100, a.rate), audio: a, buf: vec![] }));
    let mut ev = player.get_player_event_channel();
    tokio::spawn(async move {
        while let Some(e) = ev.recv().await {
            let at = |ms: u32| Some((Instant::now(), ms as f64 / 1000.0));
            match e {
                PlayerEvent::Playing { position_ms, .. } => state(|s| {
                    s.playing = true;
                    s.loading = false;
                    s.at = at(position_ms);
                }),
                PlayerEvent::PositionChanged { position_ms, .. } | PlayerEvent::PositionCorrection { position_ms, .. } | PlayerEvent::Seeked { position_ms, .. } => state(|s| s.at = at(position_ms)),
                PlayerEvent::Paused { position_ms, .. } => state(|s| {
                    s.playing = false;
                    s.at = at(position_ms);
                }),
                PlayerEvent::EndOfTrack { .. } => state(|s| s.ended = true),
                PlayerEvent::Unavailable { track_id, .. } => {
                    // Gaat het over een ander nummer (het volgende, dat alvast wordt klaargezet), dan
                    // speelt het huidige gewoon door.
                    let uri = track_id.to_uri().unwrap_or_default();
                    let retry = state(|s| {
                        if s.now != uri {
                            return false;
                        }
                        s.again += 1;
                        if s.again > 1 {
                            s.failed = true;
                        }
                        s.again == 1
                    });
                    if retry {
                        send(Cmd::Again);
                    }
                }
                _ => {}
            }
        }
    });
    Ok(Live { session, player })
}

pub fn pos() -> f64 {
    state(|s| match s.at {
        Some((t, p)) if s.playing => p + t.elapsed().as_secs_f64(),
        Some((_, p)) => p,
        None => 0.0,
    })
}

async fn token(s: &Session) -> Option<String> {
    tokio::time::timeout(Duration::from_secs(15), s.login5().auth_token()).await.ok()?.ok().map(|t| t.access_token)
}

/// Vraagt Spotify om rust, dan wachten we dat netjes af en gaan daarna verder.
fn web(url: &str, token: &str) -> Result<Value, String> {
    web_wait(url, token, false)
}
fn web_wait(url: &str, token: &str, tell: bool) -> Result<Value, String> {
    let mut left = 1200u64;
    loop {
        match net::AGENT.get(url).set("Authorization", &format!("Bearer {token}")).call() {
            Ok(r) => return r.into_json().map_err(|e| e.to_string()),
            Err(ureq::Error::Status(429, r)) => {
                let w = r.header("Retry-After").and_then(|x| x.parse().ok()).unwrap_or(3u64) + 1;
                if w > left {
                    return Err(format!("Spotify vraagt om {} minuten rust. Probeer het daarna opnieuw", w.div_ceil(60)));
                }
                left -= w;
                let mut n = w;
                while n > 0 {
                    if tell {
                        busy("spotify", Some(&format!("Spotify vraagt om even geduld, nog {n} seconden")));
                    }
                    let d = n.min(5);
                    std::thread::sleep(Duration::from_secs(d));
                    n -= d;
                }
                if tell {
                    busy("spotify", Some("Je Spotify-bibliotheek wordt opgehaald"));
                }
            }
            Err(e) => return Err(net::why(e)),
        }
    }
}

fn img(v: &Value) -> Option<String> {
    let a = v.as_array()?;
    // Ongeveer 640 breed is genoeg voor alles.
    a.first().and_then(|i| i["url"].as_str()).map(String::from)
}
fn when(v: &Value) -> i64 {
    v.as_str().and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok()).map(|d| d.timestamp()).unwrap_or(0)
}
fn track(t: &Value, added: i64) -> Option<T> {
    let names = |v: &Value| v.as_array().map(|a| a.iter().filter_map(|x| x["name"].as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default();
    let uri = t["uri"].as_str()?;
    if !uri.starts_with("spotify:track:") {
        return None;
    }
    let al = &t["album"];
    Some(Arc::new(Track {
        id: uri.into(),
        title: t["name"].as_str()?.into(),
        artist: names(&t["artists"]),
        album: al["name"].as_str().unwrap_or("").into(),
        album_artist: names(&al["artists"]),
        year: al["release_date"].as_str().and_then(|d| d.get(..4)).and_then(|y| y.parse().ok()).unwrap_or(0),
        no: t["track_number"].as_i64().unwrap_or(0) as i32 + (t["disc_number"].as_i64().unwrap_or(1) as i32 - 1) * 100,
        dur: t["duration_ms"].as_f64().unwrap_or(0.0) / 1000.0,
        art: img(&al["images"]),
        added,
        ..Default::default()
    }))
}

/// Je bewaarde nummers, albums en playlists.
fn show(v: &Value) {
        let t: Vec<T> = serde_json::from_value::<Vec<Track>>(v["tracks"].clone()).unwrap_or_default().into_iter().map(Arc::new).collect();
        let p: Vec<Playlist> = v["playlists"].as_array().map(|a| a.iter().map(|p| Playlist { name: p["name"].as_str().unwrap_or("").into(), id: p["id"].as_str().unwrap_or("").into(), art: p["art"].as_str().map(String::from), count: p["count"].as_u64().unwrap_or(0) as usize, tracks: None }).collect()).unwrap_or_default();
        change(|b| {
            b.spotify = t;
            b.playlists = p;
        });
}
fn saved() -> Option<Value> {
    serde_json::from_slice(&std::fs::read(store::dir().join("spotify.json")).ok()?).ok()
}
/// De bewaarde bibliotheek vast tonen, voordat er verbinding is.
pub fn early() {
    if known() {
        if let Some(v) = saved() {
            show(&v);
        }
    }
}

async fn library(s: Session, force: bool) {
    let file = store::dir().join("spotify.json");
    if let Some(v) = saved() {
        show(&v);
        if !force && chrono::Utc::now().timestamp() - v["at"].as_i64().unwrap_or(0) < 3600 {
            return;
        }
    }
    // Niet twee keer tegelijk ophalen: dan vraagt Spotify juist om rust.
    static ONCE: AtomicBool = AtomicBool::new(false);
    if ONCE.swap(true, Relaxed) {
        return;
    }
    fetch(s, file).await;
    ONCE.store(false, Relaxed);
}
async fn fetch(s: Session, file: std::path::PathBuf) {
    busy("spotify", Some("Je Spotify-bibliotheek wordt opgehaald"));
    match crate::spotbieb::library(&s, &|t| busy("spotify", Some(t))).await {
        Ok((t, l)) => {
            let v = json!({ "at": chrono::Utc::now().timestamp(), "tracks": t.iter().map(|t| &**t).collect::<Vec<_>>(), "playlists": l });
            store::write_private(&file, &serde_json::to_vec(&v).unwrap_or_default());
            show(&v);
            return busy("spotify", None);
        }
        Err(e) => eprintln!("Spotify, snelle route: {e}"),
    }
    // Lukt dat niet, dan de gewone web-API. Die is trager en vraagt soms om wachttijd.
    let Some(tok) = token(&s).await else { return fail("spotify", "geen toegang tot je bibliotheek".into()) };
    busy("spotify", Some("Je Spotify-bibliotheek wordt opgehaald"));
    let r = tokio::task::spawn_blocking(move || -> Result<Value, String> {
        let first = bieb::read(|b| b.spotify.is_empty());
        let mut map: Vec<T> = vec![];
        let mut seen = std::collections::HashSet::new();
        let pages = |first: &str, f: &mut dyn FnMut(&Value)| -> Result<(), String> {
            let mut next = Some(first.to_string());
            while let Some(u) = next {
                let v = web_wait(&u, &tok, true)?;
                v["items"].as_array().into_iter().flatten().for_each(|x| f(x));
                next = v["next"].as_str().map(String::from);
            }
            Ok(())
        };
        pages("https://api.spotify.com/v1/me/tracks?limit=50", &mut |i| {
            if let Some(t) = track(&i["track"], when(&i["added_at"])).filter(|t| seen.insert(t.id.clone())) {
                map.push(t);
                // Tijdens het ophalen al laten zien wat er is.
                if first && map.len() % 100 == 0 {
                    change(|b| b.spotify = map.clone());
                }
            }
        })?;
        if first {
            change(|b| b.spotify = map.clone());
        }
        pages("https://api.spotify.com/v1/me/albums?limit=20", &mut |i| {
            let a = &i["album"];
            for t in a["tracks"]["items"].as_array().into_iter().flatten() {
                let mut t = t.clone();
                t["album"] = json!({ "name": a["name"], "artists": a["artists"], "release_date": a["release_date"], "images": a["images"] });
                if let Some(t) = track(&t, when(&i["added_at"])).filter(|t| seen.insert(t.id.clone())) {
                    map.push(t);
                }
            }
        })?;
        let mut lists = vec![];
        pages("https://api.spotify.com/v1/me/playlists?limit=50", &mut |p| {
            if p.is_object() {
                let n = if p["items"]["total"].is_u64() { &p["items"]["total"] } else { &p["tracks"]["total"] };
                lists.push(json!({ "name": p["name"], "id": p["id"], "art": img(&p["images"]), "count": n }));
            }
        })?;
        Ok(json!({ "at": chrono::Utc::now().timestamp(), "tracks": map.iter().map(|t| &**t).collect::<Vec<_>>(), "playlists": lists }))
    })
    .await
    .unwrap_or(Err("mislukt".into()));
    match r {
        Ok(v) => {
            store::write_private(&file, &serde_json::to_vec(&v).unwrap_or_default());
            show(&v);
            busy("spotify", None);
        }
        Err(e) => fail("spotify", e),
    }
}

/// De nummers van een playlist, via Spotify's eigen route (werkt ook voor playlists van anderen).
async fn open_playlist(s: Session, id: String) {
    let get = async {
        let uri = SpotifyUri::Playlist { user: None, id: SpotifyId::from_base62(&id).ok()? };
        let p = SpPlaylist::get(&s, &uri).await.ok()?;
        let l: Vec<(String, i64)> = p.contents.items.iter().filter(|i| matches!(i.id, SpotifyUri::Track { .. })).filter_map(|i| Some((i.id.to_uri().ok()?, 0))).collect();
        let list = crate::spotbieb::tracks(&s, &l, &|_| ()).await.ok()?;
        Some(list)
    };
    let l = tokio::time::timeout(Duration::from_secs(60), get).await.ok().flatten().unwrap_or_default();
    change(|b| {
        if let Some(p) = b.playlists.iter_mut().find(|p| p.id == id) {
            p.tracks = Some(l);
        }
    });
}

/// `--proef-spotify`: kijkt of ophalen werkt en laat alleen aantallen zien.
pub fn probe() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let dir = store::sub("spotify");
        let c = Cache::new(Some(&dir), None, None, None).unwrap().credentials().expect("niet ingelogd");
        let s = Session::new(SessionConfig { client_id: CLIENT.into(), ..Default::default() }, None);
        s.connect(c, false).await.expect("verbinden");
        let t = Instant::now();
        match crate::spotbieb::library(&s, &|_| ()).await {
            Ok((l, p)) => println!("{} nummers, {} met hoes, {} met jaar, {} playlists, {} met plaatje, {:.1} s", l.len(), l.iter().filter(|t| t.art.is_some()).count(), l.iter().filter(|t| t.year > 0).count(), p.len(), p.iter().filter(|p| p["art"].is_string()).count(), t.elapsed().as_secs_f32()),
            Err(e) => println!("bibliotheek: FOUT {e}"),
        }
        println!("zoeken: {:?}", crate::spotbieb::search(&s, "vivaldi four seasons").await.map(|l| l.len()));
    });
    // Echt afspelen, zonder geluid: twee nummers kort achter elkaar.
    start(Audio::start(0.0, true));
    std::thread::sleep(Duration::from_secs(4));
    for uri in ["spotify:track:4uLU6hMCjMI75M1A2tKUQC", "spotify:track:7qiZfU4dY1lWllzX7mPBI3"] {
        send(Cmd::Load(uri.into(), 0.0));
        let t = Instant::now();
        std::thread::sleep(Duration::from_millis(300));
        while t.elapsed().as_secs() < 15 && pos() < 3.0 && !state(|s| s.failed) {
            std::thread::sleep(Duration::from_millis(100));
        }
        println!("{uri}: {:.1} s gespeeld na {:.1} s, mislukt: {}", pos(), t.elapsed().as_secs_f32(), state(|s| s.failed));
    }
    let wait = |n: u64| std::thread::sleep(Duration::from_millis(n));
    send(Cmd::Preload("spotify:track:0000000000000000000001".into()));
    wait(3000);
    println!("volgende nummer kapot: het huidige {}", if state(|s| s.failed) { "STOPT" } else { "speelt door" });
    send(Cmd::Again);
    wait(500);
    let t = Instant::now();
    while t.elapsed().as_secs() < 15 && !(pos() > 1.0 && state(|s| s.playing && !s.loading)) {
        wait(50);
    }
    println!("na nieuwe verbinding: {:.1} s gespeeld, na {:.1} s", pos(), t.elapsed().as_secs_f32());
    send(Cmd::Load("spotify:track:0000000000000000000001".into(), 0.0));
    let t = Instant::now();
    wait(300);
    while t.elapsed().as_secs() < 20 && !state(|s| s.failed) {
        wait(50);
    }
    println!("onbestaand nummer: mislukt {} na {:.1} s, reden {:?}", state(|s| s.failed), t.elapsed().as_secs_f32(), state(|s| s.why.clone()));
    send(Cmd::Stop);
}
