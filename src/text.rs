//! Letters: Segoe UI zoals in het origineel. Op Windows staat dat lettertype er al; op een Mac
//! lezen we het uit Office als dat geïnstalleerd is (het gaat dus nooit met de app mee).

use std::collections::HashMap;
use std::io::Read;
use std::rc::Rc;
use swash::{CacheKey, FontRef, scale::{Render, ScaleContext, Source, image::Image}, shape::ShapeContext, zeno::Format};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum W {
    Light,
    Semilight,
    Regular,
    Semibold,
}

struct Face {
    data: Vec<u8>,
    offset: u32,
    key: CacheKey,
    upem: f32,
}
impl Face {
    fn get(&self) -> FontRef<'_> {
        FontRef { data: &self.data, offset: self.offset, key: self.key }
    }
}

pub struct G {
    pub font: usize,
    pub id: u16,
    pub x: f32,
    pub y: f32,
}

pub struct Fonts {
    faces: Vec<Face>,
    shape: ShapeContext,
    scale: ScaleContext,
    cache: HashMap<(String, W), (Rc<Vec<G>>, f32)>,
}

/// WOFF 1 uitpakken tot een gewoon lettertypebestand.
fn unwoff(d: &[u8]) -> Option<Vec<u8>> {
    if d.get(..4)? != b"wOFF" {
        return Some(d.to_vec());
    }
    let u16a = |o: usize| Some(u16::from_be_bytes(d.get(o..o + 2)?.try_into().ok()?));
    let u32a = |o: usize| Some(u32::from_be_bytes(d.get(o..o + 4)?.try_into().ok()?));
    let n = u16a(12)? as usize;
    let mut out = d.get(4..8)?.to_vec();
    out.extend((n as u16).to_be_bytes());
    out.extend([0; 6]);
    let mut body: Vec<u8> = vec![];
    for i in 0..n {
        let e = 44 + i * 20;
        let (off, comp, orig) = (u32a(e + 4)? as usize, u32a(e + 8)? as usize, u32a(e + 12)? as usize);
        let raw = d.get(off..off + comp)?;
        let mut t = vec![];
        if comp < orig {
            flate2::read::ZlibDecoder::new(raw).read_to_end(&mut t).ok()?;
        } else {
            t.extend(raw);
        }
        out.extend(d.get(e..e + 4)?);
        out.extend(d.get(e + 16..e + 20)?);
        out.extend(((12 + n * 16 + body.len()) as u32).to_be_bytes());
        out.extend((t.len() as u32).to_be_bytes());
        body.extend(t);
        while body.len() % 4 != 0 {
            body.push(0);
        }
    }
    out.extend(body);
    Some(out)
}

fn load(path: &str, index: usize) -> Option<Face> {
    let data = unwoff(&std::fs::read(path).ok()?)?;
    let f = FontRef::from_index(&data, index)?;
    let (offset, key, upem) = (f.offset, f.key, f.metrics(&[]).units_per_em as f32);
    Some(Face { data, offset, key, upem })
}

fn office(name: &str) -> Option<Face> {
    for app in ["Word", "Excel", "PowerPoint", "OneNote", "Outlook"] {
        let dir = format!("/Applications/Microsoft {app}.app/Contents/Resources/sdx/FA000000002/OfflineFiles");
        let Ok(list) = std::fs::read_dir(&dir) else { continue };
        for e in list.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with(&format!("{name}_")) && n.ends_with(".woff") {
                if let Some(f) = load(&e.path().to_string_lossy(), 0) {
                    return Some(f);
                }
            }
        }
    }
    None
}

impl Fonts {
    pub fn load() -> Fonts {
        let mut faces = vec![];
        for (web, win, helv) in [("segoeui-light", "segoeuil.ttf", 7), ("segoeui-semilight", "segoeuisl.ttf", 7), ("segoeui-regular", "segoeui.ttf", 0), ("segoeui-semibold", "seguisb.ttf", 10)] {
            let f = load(&format!("C:\\Windows\\Fonts\\{win}"), 0)
                .or_else(|| office(web))
                .or_else(|| load("/System/Library/Fonts/HelveticaNeue.ttc", helv))
                .or_else(|| load("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 0))
                .expect("geen lettertype gevonden");
            faces.push(f);
        }
        for p in ["/System/Library/Fonts/Supplemental/Arial Unicode.ttf", "/Library/Fonts/Arial Unicode.ttf", "/System/Library/Fonts/Apple Symbols.ttf", "C:\\Windows\\Fonts\\seguisym.ttf"] {
            faces.extend(load(p, 0));
        }
        Fonts { faces, shape: ShapeContext::new(), scale: ScaleContext::new(), cache: HashMap::new() }
    }

    /// Tekst omzetten naar letters met plaats (bij lettergrootte 1) en totale breedte.
    pub fn shape(&mut self, s: &str, w: W) -> (Rc<Vec<G>>, f32) {
        if let Some(h) = self.cache.get(&(s.to_string(), w)) {
            return h.clone();
        }
        let main = w as usize;
        let pick = |c: char| {
            if self.faces[main].get().charmap().map(c) != 0 || c.is_whitespace() {
                return main;
            }
            (4..self.faces.len()).find(|&i| self.faces[i].get().charmap().map(c) != 0).unwrap_or(main)
        };
        let mut runs: Vec<(usize, String)> = vec![];
        for c in s.chars() {
            let c = if c == '\n' || c == '\t' { ' ' } else { c };
            let f = pick(c);
            match runs.last_mut() {
                Some(l) if l.0 == f => l.1.push(c),
                _ => runs.push((f, c.to_string())),
            }
        }
        let mut out = vec![];
        let mut x = 0.0;
        for (f, t) in runs {
            let face = &self.faces[f];
            let mut sh = self.shape.builder(face.get()).size(face.upem).build();
            sh.add_str(&t);
            sh.shape_with(|c| {
                for g in c.glyphs {
                    out.push(G { font: f, id: g.id, x: x + g.x / face.upem, y: g.y / face.upem });
                    x += g.advance / face.upem;
                }
            });
        }
        if self.cache.len() > 6000 {
            self.cache.clear();
        }
        let v = (Rc::new(out), x);
        self.cache.insert((s.to_string(), w), v.clone());
        v
    }

    pub fn raster(&mut self, font: usize, id: u16, ppem: f32) -> Option<Image> {
        let mut sc = self.scale.builder(self.faces[font].get()).size(ppem).hint(false).build();
        Render::new(&[Source::Outline]).format(Format::Alpha).render(&mut sc, id)
    }
}
