//! De bibliotheek: alles wat er te zien en te horen is, van je eigen mappen en van je accounts.

use crate::av::Media;
use crate::iptv::{Catalog, Epg};
use crate::store;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, LazyLock, RwLock};
use std::time::UNIX_EPOCH;

#[derive(Clone, Default, Serialize, Deserialize, Debug)]
pub struct Track {
    /// Bestandspad, `spotify:track:…` of een radio-adres.
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub genre: String,
    pub composer: String,
    pub year: i32,
    pub no: i32,
    pub dur: f64,
    pub art: Option<String>,
    pub added: i64,
}
pub type T = Arc<Track>;

impl Track {
    pub fn is_spotify(&self) -> bool {
        self.id.starts_with("spotify:")
    }
    pub fn is_radio(&self) -> bool {
        self.id.starts_with("http")
    }
    pub fn by(&self) -> &str {
        if self.album_artist.is_empty() { &self.artist } else { &self.album_artist }
    }
}

#[derive(Clone, Default)]
pub struct Playlist {
    pub name: String,
    pub id: String,
    pub art: Option<String>,
    pub count: usize,
    pub tracks: Option<Vec<T>>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Foto {
    /// Sleutel voor de plaatjeslader (pad of `jotta:…`).
    pub key: String,
    pub name: String,
    pub date: i64,
    pub video: bool,
    pub size: u64,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub cloud: bool,
    pub date: i64,
    pub items: Vec<Foto>,
}

#[derive(Clone, Default)]
pub struct Station {
    pub name: String,
    pub url: String,
    pub logo: Option<String>,
    pub tags: String,
}

#[derive(Clone, Default)]
pub struct Recording {
    pub title: String,
    pub path: String,
    pub date: i64,
    pub dur: f64,
}

#[derive(Default)]
pub struct Bieb {
    pub local: Vec<T>,
    pub spotify: Vec<T>,
    pub playlists: Vec<Playlist>,
    pub folders: Vec<Folder>,
    pub cloud: Vec<Folder>,
    pub videos: Vec<Foto>,
    pub catalog: Arc<Catalog>,
    pub epg: Arc<Epg>,
    pub radio: Vec<Station>,
    pub recordings: Vec<Recording>,
    /// Wat er bezig is, per onderdeel ("muziek", "iptv", …).
    pub busy: HashMap<&'static str, String>,
    pub errors: HashMap<&'static str, String>,
}

pub static BIEB: LazyLock<RwLock<Bieb>> = LazyLock::new(Default::default);
static REV: AtomicU64 = AtomicU64::new(1);

pub fn rev() -> u64 {
    REV.load(Relaxed)
}
pub fn change<X>(f: impl FnOnce(&mut Bieb) -> X) -> X {
    let r = f(&mut BIEB.write().unwrap());
    REV.fetch_add(1, Relaxed);
    r
}
pub fn read<X>(f: impl FnOnce(&Bieb) -> X) -> X {
    f(&BIEB.read().unwrap())
}
pub fn busy(k: &'static str, s: Option<&str>) {
    change(|b| match s {
        Some(s) => {
            b.busy.insert(k, s.into());
            b.errors.remove(k);
        }
        None => {
            b.busy.remove(k);
        }
    });
}
pub fn fail(k: &'static str, e: String) {
    change(|b| {
        b.busy.remove(k);
        b.errors.insert(k, e);
    });
}

const AUDIO: &[&str] = &["mp3", "m4a", "flac", "ogg", "opus", "wav", "aac", "wma", "aiff", "aif", "alac"];
const IMAGE: &[&str] = &["jpg", "jpeg", "png", "webp", "gif", "bmp", "tif", "tiff", "heic", "heif"];
const VIDEO: &[&str] = &["mp4", "mkv", "mov", "avi", "m4v", "webm", "wmv", "mpg", "mpeg", "ts", "flv", "3gp"];
pub fn kind(name: &str) -> char {
    let e = name.rsplit('.').next().unwrap_or("").to_lowercase();
    let e = e.as_str();
    if AUDIO.contains(&e) { 'a' } else if IMAGE.contains(&e) { 'i' } else if VIDEO.contains(&e) { 'v' } else { '-' }
}

const VIDEOS: &str = if cfg!(windows) { "Videos" } else { "Movies" };
/// De mappen waarin gezocht wordt; standaard je muziek-, foto- en filmmap.
pub fn roots(k: &str) -> Vec<String> {
    if store::get(&format!("mappen_{k}")).is_array() {
        return store::list(&format!("mappen_{k}"));
    }
    if std::env::var("MC_DIR").is_ok() {
        return vec![];
    }
    let n = match k {
        "muziek" => "Music",
        "foto" => "Pictures",
        "video" => VIDEOS,
        _ => return vec![],
    };
    vec![store::home(n).to_string_lossy().into_owned()]
}
pub fn set_roots(k: &str, v: Vec<String>) {
    store::set(&format!("mappen_{k}"), json!(v));
}

fn walk(dir: &Path, depth: usize, f: &mut dyn FnMut(&Path, &std::fs::Metadata)) {
    if depth > 12 {
        return;
    }
    let Ok(l) = std::fs::read_dir(dir) else { return };
    for e in l.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        // Verborgen mappen en Mac-pakketten (Foto's-bibliotheek, apps) overslaan.
        if name.starts_with('.') || [".photoslibrary", ".musiclibrary", ".app", ".tvlibrary", ".bundle", ".logicx", ".band", ".fcpbundle"].iter().any(|x| name.ends_with(x)) {
            continue;
        }
        let Ok(m) = e.metadata() else { continue };
        if m.is_dir() {
            walk(&e.path(), depth + 1, f);
        } else if m.is_file() && m.len() > 0 {
            f(&e.path(), &m);
        }
    }
}
fn mtime(m: &std::fs::Metadata) -> i64 {
    m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0)
}
fn stem(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

fn probe_track(p: &Path, added: i64) -> Track {
    let path = p.to_string_lossy().into_owned();
    let mut t = Track { id: path.clone(), title: stem(p), added, artist: "Onbekende artiest".into(), album: "Onbekend album".into(), ..Default::default() };
    if let Some(m) = Media::probe(&path) {
        let i = m.info();
        t.dur = i.duration;
        let set = |k: &str, f: &mut String| {
            if let Some(v) = m.tag(k) {
                *f = v;
            }
        };
        set("title", &mut t.title);
        set("artist", &mut t.artist);
        set("album", &mut t.album);
        set("album_artist", &mut t.album_artist);
        set("genre", &mut t.genre);
        set("composer", &mut t.composer);
        let n = |k: &str| m.tag(k).and_then(|s| s.chars().take_while(|c| c.is_ascii_digit()).take(4).collect::<String>().parse().ok()).unwrap_or(0);
        t.year = n("date");
        t.no = n("track");
        if i.has_cover != 0 {
            t.art = Some(format!("art:{path}"));
        }
    }
    if t.art.is_none() {
        if let Some(d) = p.parent() {
            t.art = ["cover.jpg", "folder.jpg", "Folder.jpg", "cover.png", "Cover.jpg", "AlbumArt.jpg"].iter().map(|n| d.join(n)).find(|x| x.exists()).map(|x| x.to_string_lossy().into_owned());
        }
    }
    t
}

/// Staat muziek van deze computer aan, of alleen Spotify?
pub fn local_music() -> bool {
    store::flag("lokale_muziek", true)
}
pub fn set_local_music(on: bool) {
    store::set("lokale_muziek", json!(on));
    change(|b| b.local.clear());
    if on {
        std::thread::spawn(scan_music);
    }
}
fn scan_music() {
    if !local_music() {
        return change(|b| b.local.clear());
    }
    busy("muziek", Some("Je muziek wordt doorzocht"));
    let cache_file = store::dir().join("muziek.json");
    let old: HashMap<String, Track> = std::fs::read(&cache_file).ok().and_then(|d| serde_json::from_slice::<Vec<Track>>(&d).ok()).unwrap_or_default().into_iter().map(|t| (t.id.clone(), t)).collect();
    let mut files: Vec<(PathBuf, i64)> = vec![];
    for r in roots("muziek") {
        walk(Path::new(&r), 0, &mut |p, m| {
            if kind(&p.to_string_lossy()) == 'a' {
                files.push((p.into(), mtime(m)));
            }
        });
    }
    let mut out: Vec<T> = vec![];
    let show = |out: &Vec<T>| {
        let mut l = out.clone();
        l.sort_by_cached_key(|t| t.title.to_lowercase());
        // Pas onder het slot kijken: hij kan tijdens het zoeken zijn uitgezet.
        change(|b| b.local = if local_music() { l } else { vec![] });
    };
    let fresh = files.iter().any(|(p, m)| old.get(&*p.to_string_lossy()).is_none_or(|t| t.added != *m));
    for (i, (p, m)) in files.iter().enumerate() {
        out.push(Arc::new(match old.get(&*p.to_string_lossy()) {
            Some(t) if t.added == *m => t.clone(),
            _ => probe_track(p, *m),
        }));
        if fresh && i % 300 == 299 {
            show(&out);
        }
    }
    show(&out);
    if fresh || out.len() != old.len() {
        let _ = std::fs::write(&cache_file, serde_json::to_vec(&out.iter().map(|t| &**t).collect::<Vec<_>>()).unwrap_or_default());
    }
    busy("muziek", None);
}

fn scan_pictures() {
    let mut map: HashMap<PathBuf, Folder> = HashMap::new();
    let mut videos = vec![];
    let mut seen = std::collections::HashSet::new();
    for (which, r) in roots("foto").into_iter().map(|r| (0, r)).chain(roots("video").into_iter().map(|r| (1, r))) {
        walk(Path::new(&r), 0, &mut |p, m| {
            let path = p.to_string_lossy().into_owned();
            let k = kind(&path);
            if !(k == 'v' || k == 'i' && which == 0) || !seen.insert(path.clone()) {
                return;
            }
            let f = Foto { key: path, name: stem(p), date: mtime(m), video: k == 'v', size: m.len() };
            if k == 'v' {
                videos.push(f.clone());
            }
            if which == 0 {
                let d = p.parent().unwrap_or(Path::new("/")).to_path_buf();
                let e = map.entry(d.clone()).or_insert_with(|| Folder { id: d.to_string_lossy().into_owned(), name: d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), ..Default::default() });
                e.date = e.date.max(f.date);
                e.items.push(f);
            }
        });
    }
    let mut l: Vec<Folder> = map.into_values().collect();
    for f in &mut l {
        f.items.sort_by_key(|x| x.date);
    }
    l.sort_by_cached_key(|f| f.name.to_lowercase());
    videos.sort_by_cached_key(|v| v.name.to_lowercase());
    change(|b| {
        b.folders = l;
        b.videos = videos;
    });
}

pub fn rec_dir() -> PathBuf {
    let d = match store::text("opnamemap") {
        s if !s.is_empty() => PathBuf::from(s),
        _ if std::env::var("MC_DIR").is_ok() => store::dir().join("Opnamen"),
        _ => store::home(VIDEOS).join("Mediacentrum-opnamen"),
    };
    let _ = std::fs::create_dir_all(&d);
    d
}
pub fn scan_recordings() {
    let mut l = vec![];
    walk(&rec_dir(), 0, &mut |p, m| {
        let path = p.to_string_lossy().into_owned();
        if kind(&path) != 'v' {
            return;
        }
        let i = Media::probe(&path);
        l.push(Recording { title: i.as_ref().and_then(|i| i.tag("title")).unwrap_or(stem(p)), dur: i.map(|i| i.info().duration).unwrap_or(0.0), path, date: mtime(m) });
    });
    l.sort_by_key(|r| -r.date);
    change(|b| b.recordings = l);
}

pub fn scan() {
    std::thread::spawn(scan_pictures);
    std::thread::spawn(scan_music);
    std::thread::spawn(scan_recordings);
}

// ---- sterren en hoe vaak iets gespeeld is ----
pub fn stars(id: &str) -> u8 {
    store::get("sterren").get(id).and_then(|v| v.as_u64()).unwrap_or(0) as u8
}
pub fn set_stars(id: &str, n: u8) {
    let mut v = store::get("sterren");
    if !v.is_object() {
        v = json!({});
    }
    v[id] = json!(if stars(id) == n { 0 } else { n });
    store::set("sterren", v);
    change(|_| ());
}
pub fn played(id: &str) {
    let mut v = store::get("gespeeld");
    if !v.is_object() {
        v = json!({});
    }
    v[id] = json!(v.get(id).and_then(|x| x.as_u64()).unwrap_or(0) + 1);
    store::set("gespeeld", v);
}
pub fn all_tracks() -> Vec<T> {
    read(|b| {
        let mut l: Vec<T> = b.local.iter().chain(&b.spotify).cloned().collect();
        l.sort_by_cached_key(|t| t.title.to_lowercase());
        l
    })
}
