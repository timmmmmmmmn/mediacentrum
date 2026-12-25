//! Plaatjes laden op de achtergrond: bestanden, hoezen uit muziek, beelden uit video's,
//! Jottacloud en het web. Wat lang niet in beeld was, gaat weer weg.

use crate::av::Media;
use crate::gfx::Gfx;
use crate::{jotta, net, store};
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};

type Key = (String, bool);
type Pixels = Option<(u32, u32, Vec<u8>)>;

struct Entry {
    tex: Option<usize>,
    size: (u32, u32),
    /// Wanneer het klaar was en wanneer het voor het laatst getekend is.
    ready: f32,
    used: f32,
    failed: bool,
}

pub struct Images {
    map: HashMap<Key, Entry>,
    queue: Arc<(Mutex<VecDeque<Key>>, Condvar)>,
    rx: Receiver<(Key, Pixels)>,
    pub waiting: usize,
}

#[derive(Clone, Copy)]
pub struct Img {
    pub id: usize,
    pub size: (u32, u32),
    /// Seconden sinds het binnenkwam (voor het invloeien).
    pub age: f32,
}

impl Images {
    pub fn new() -> Images {
        let queue: Arc<(Mutex<VecDeque<Key>>, Condvar)> = Arc::default();
        let (tx, rx): (Sender<(Key, Pixels)>, _) = channel();
        for _ in 0..5 {
            let (q, tx) = (queue.clone(), tx.clone());
            std::thread::spawn(move || {
                loop {
                    let k = {
                        let mut l = q.0.lock().unwrap();
                        loop {
                            // Het laatst gevraagde eerst: dat is wat je nu ziet.
                            if let Some(k) = l.pop_back() {
                                break k;
                            }
                            l = q.1.wait(l).unwrap();
                        }
                    };
                    let d = std::panic::catch_unwind(|| load(&k.0, if k.1 { 2560 } else { 384 })).unwrap_or(None);
                    if tx.send((k, d)).is_err() {
                        return;
                    }
                }
            });
        }
        Images { map: HashMap::new(), queue, rx, waiting: 0 }
    }

    pub fn get(&mut self, key: &str, big: bool, now: f32) -> Option<Img> {
        let k = (key.to_string(), big);
        if let Some(e) = self.map.get_mut(&k) {
            e.used = now;
            return e.tex.map(|id| Img { id, size: e.size, age: now - e.ready });
        }
        self.waiting += 1;
        self.queue.0.lock().unwrap().push_back(k.clone());
        self.queue.1.notify_one();
        self.map.insert(k, Entry { tex: None, size: (1, 1), ready: 0.0, used: now, failed: false });
        None
    }
    pub fn failed(&self, key: &str, big: bool) -> bool {
        self.map.get(&(key.to_string(), big)).is_some_and(|e| e.failed)
    }

    /// Klaar gekomen plaatjes naar de grafische kaart; geeft terug of er iets nieuws is.
    pub fn pump(&mut self, g: &mut Gfx, now: f32) -> bool {
        let mut any = false;
        for _ in 0..12 {
            let Ok((k, d)) = self.rx.try_recv() else { break };
            self.waiting = self.waiting.saturating_sub(1);
            any = true;
            if let Some(e) = self.map.get_mut(&k) {
                match d {
                    Some((w, h, px)) => {
                        e.tex = Some(g.add_image(w, h, &px));
                        e.size = (w, h);
                        e.ready = now;
                    }
                    None => e.failed = true,
                }
            }
        }
        let big = self.map.iter().filter(|(k, e)| k.1 && e.tex.is_some()).count();
        if self.map.len() > 900 || big > 6 {
            let mut old: Vec<(f32, Key)> = self.map.iter().filter(|(k, e)| now - e.used > 2.0 && (e.tex.is_some() || e.failed) && (k.1 || self.map.len() > 900)).map(|(k, e)| (e.used, k.clone())).collect();
            old.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, k) in old.into_iter().take(150) {
                if let Some(t) = self.map.remove(&k).and_then(|e| e.tex) {
                    g.drop_image(t);
                }
            }
        }
        any
    }
}

fn hash(s: &str) -> String {
    let mut h = std::hash::DefaultHasher::new();
    s.hash(&mut h);
    format!("{:016x}", h.finish())
}

fn decode(d: &[u8], max: u32) -> Pixels {
    use image::ImageDecoder;
    let mut dec = image::ImageReader::new(std::io::Cursor::new(d)).with_guessed_format().ok()?.into_decoder().ok()?;
    let o = dec.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut i = image::DynamicImage::from_decoder(dec).ok()?;
    if i.width().max(i.height()) > max {
        i = i.thumbnail(max, max);
    }
    i.apply_orientation(o);
    let i = i.into_rgba8();
    Some((i.width(), i.height(), i.into_raw()))
}

/// iPhone-foto's (HEIC): laat macOS ze omzetten.
fn heic(path: &str, max: u32) -> Pixels {
    let out = std::env::temp_dir().join(format!("mc-{}-{max}.jpg", hash(path)));
    std::process::Command::new("sips").args(["-s", "format", "jpeg", "-Z", &max.to_string(), path, "--out"]).arg(&out).output().ok()?;
    let d = std::fs::read(&out).ok();
    let _ = std::fs::remove_file(&out);
    decode(&d?, max)
}
fn is_heic(p: &str) -> bool {
    let l = p.to_lowercase();
    l.ends_with(".heic") || l.ends_with(".heif")
}

fn load(key: &str, max: u32) -> Pixels {
    if let Some(p) = key.strip_prefix("art:") {
        return decode(&Media::probe(p)?.cover()?, max.min(900));
    }
    let web = key.starts_with("http");
    let cloud = key.strip_prefix("jotta:");
    let video = crate::bieb::kind(key) == 'v';
    if !web && cloud.is_none() && !video {
        return if is_heic(key) { heic(key, max) } else { decode(&std::fs::read(key).ok()?, max) };
    }
    // Alles wat moeite kost bewaren we klein op schijf.
    let file = store::sub("plaatjes").join(format!("{}-{max}.jpg", hash(key)));
    if let Ok(d) = std::fs::read(&file) {
        return decode(&d, max);
    }
    let raw = if web {
        net::bytes(key, "", 20 << 20).ok()?
    } else if let Some(p) = cloud {
        let t = jotta::access().ok()?;
        let thumb = |s: &str| net::bytes(&jotta::url(p, &format!("?mode=thumb&ts={s}")), &t, 20 << 20).ok().filter(|d| decode(d, 64).is_some());
        match thumb(if max > 1000 { "WXL" } else { "WL" }) {
            Some(d) => d,
            None if video => vec![],
            None => {
                let d = net::bytes(&jotta::url(p, "?mode=bin"), &t, 60 << 20).ok()?;
                if is_heic(p) {
                    let tmp = std::env::temp_dir().join(format!("mc-{}.heic", hash(p)));
                    std::fs::write(&tmp, &d).ok()?;
                    let r = heic(&tmp.to_string_lossy(), max);
                    let _ = std::fs::remove_file(&tmp);
                    return r;
                }
                d
            }
        }
    } else {
        vec![]
    };
    let px = if raw.is_empty() {
        match cloud {
            Some(p) => Media::thumb(&jotta::url(p, "?mode=bin"), &format!("Authorization: Bearer {}\r\n", jotta::access().ok()?), max.min(960)),
            None => Media::thumb(key, "", max.min(960)),
        }?
    } else {
        decode(&raw, max)?
    };
    // Doorzichtige logo's als png bewaren, de rest als jpg.
    let clear = px.2.chunks(4).any(|p| p[3] < 250);
    let mut out = std::io::Cursor::new(vec![]);
    let ok = if clear {
        image::write_buffer_with_format(&mut out, &px.2, px.0, px.1, image::ExtendedColorType::Rgba8, image::ImageFormat::Png).is_ok()
    } else {
        let rgb: Vec<u8> = px.2.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88).encode(&rgb, px.0, px.1, image::ExtendedColorType::Rgb8).is_ok()
    };
    if ok {
        let _ = std::fs::write(&file, out.into_inner());
    }
    Some(px)
}
