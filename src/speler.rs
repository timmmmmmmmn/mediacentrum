//! De muziekspeler: wachtrij, willekeurig, herhalen; speelt bestanden, radio en Spotify door elkaar.

use crate::audio::Audio;
use crate::av::AvPlayer;
use crate::bieb::{self, T};
use crate::spotify::{self, Cmd};
use std::sync::Arc;

pub struct Speler {
    pub audio: Arc<Audio>,
    pub queue: Vec<T>,
    pub at: usize,
    av: Option<AvPlayer>,
    spot: bool,
    pub shuffle: bool,
    pub repeat: bool,
    order: Vec<usize>,
    counted: bool,
    preloaded: bool,
    fails: usize,
    pub paused: bool,
}

fn seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(7)
}
pub fn mix_up(n: usize) -> Vec<usize> {
    let mut v: Vec<usize> = (0..n).collect();
    let mut s = seed() | 1;
    for i in (1..n).rev() {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        v.swap(i, (s % (i as u64 + 1)) as usize);
    }
    v
}

impl Speler {
    pub fn new(audio: Arc<Audio>) -> Speler {
        Speler { audio, queue: vec![], at: 0, av: None, spot: false, shuffle: false, repeat: false, order: vec![], counted: false, preloaded: false, fails: 0, paused: false }
    }
    pub fn current(&self) -> Option<&T> {
        if self.active() { self.queue.get(self.at) } else { None }
    }
    pub fn active(&self) -> bool {
        self.av.is_some() || self.spot
    }
    pub fn playing(&self) -> bool {
        self.active() && !self.paused
    }
    pub fn play(&mut self, q: Vec<T>, at: usize) {
        if q.is_empty() {
            return;
        }
        self.queue = q;
        self.at = at.min(self.queue.len() - 1);
        self.fails = 0;
        self.reorder();
        self.begin();
    }
    pub fn add(&mut self, l: Vec<T>) {
        if self.active() {
            self.queue.extend(l);
            self.reorder();
        } else {
            self.play(l, 0);
        }
    }
    fn reorder(&mut self) {
        self.order = mix_up(self.queue.len());
        if let Some(i) = self.order.iter().position(|x| *x == self.at) {
            self.order.swap(0, i);
        }
    }
    pub fn set_shuffle(&mut self, on: bool) {
        self.shuffle = on;
        self.reorder();
    }
    fn begin(&mut self) {
        self.av = None;
        self.counted = false;
        self.preloaded = false;
        self.paused = false;
        let t = self.queue[self.at].clone();
        if t.is_spotify() {
            self.spot = true;
            spotify::state(|s| {
                s.ended = false;
                s.failed = false;
                s.at = None;
            });
            spotify::send(Cmd::Load(t.id.clone(), 0.0));
        } else {
            if std::mem::take(&mut self.spot) {
                spotify::send(Cmd::Stop);
            }
            self.av = Some(AvPlayer::play(&self.audio, &t.id, "", false, t.is_radio(), 0.0));
        }
    }
    fn step(&self, d: i64) -> Option<usize> {
        let n = self.queue.len() as i64;
        if n == 0 {
            return None;
        }
        let here = if self.shuffle { self.order.iter().position(|x| *x == self.at)? as i64 } else { self.at as i64 };
        let mut to = here + d;
        if to < 0 || to >= n {
            if !self.repeat {
                return None;
            }
            to = to.rem_euclid(n);
        }
        Some(if self.shuffle { self.order[to as usize] } else { to as usize })
    }
    pub fn next(&mut self) {
        match self.step(1) {
            Some(i) => {
                self.at = i;
                self.begin();
            }
            None => self.stop(),
        }
    }
    pub fn prev(&mut self) {
        if self.pos() > 4.0 {
            return self.seek(0.0);
        }
        if let Some(i) = self.step(-1) {
            self.at = i;
            self.begin();
        }
    }
    pub fn toggle(&mut self) {
        if !self.active() {
            if !self.queue.is_empty() {
                self.begin();
            }
            return;
        }
        self.pause(!self.paused);
    }
    pub fn pause(&mut self, p: bool) {
        self.paused = p;
        if self.spot {
            spotify::send(if p { Cmd::Pause } else { Cmd::Play });
        }
        if let Some(a) = &self.av {
            a.pause(p);
        }
    }
    pub fn stop(&mut self) {
        self.av = None;
        if std::mem::take(&mut self.spot) {
            spotify::send(Cmd::Stop);
        }
        self.paused = false;
    }
    pub fn seek(&mut self, t: f64) {
        if self.spot {
            spotify::send(Cmd::Seek(t.max(0.0)));
        }
        if let Some(a) = &self.av {
            a.seek(t);
        }
    }
    pub fn pos(&self) -> f64 {
        if self.spot { spotify::pos().min(self.dur().max(0.0)) } else { self.av.as_ref().map(|a| a.pos()).unwrap_or(0.0) }
    }
    pub fn dur(&self) -> f64 {
        let t = self.queue.get(self.at).map(|t| t.dur).unwrap_or(0.0);
        if t > 0.0 { t } else { self.av.as_ref().map(|a| a.info().duration).unwrap_or(0.0) }
    }
    /// Elke tel kijken of het nummer klaar is. Geeft een melding terug als iets niet wil spelen.
    pub fn tick(&mut self) -> Option<String> {
        if !self.active() {
            return None;
        }
        if !self.counted && self.pos() > 20.0 {
            self.counted = true;
            self.fails = 0;
            bieb::played(&self.queue[self.at].id);
        }
        if !self.preloaded && self.dur() > 0.0 && self.dur() - self.pos() < 25.0 {
            self.preloaded = true;
            if let Some(t) = self.step(1).map(|i| &self.queue[i]).filter(|t| t.is_spotify() && self.spot) {
                spotify::send(Cmd::Preload(t.id.clone()));
            }
        }
        let (ended, failed) = if self.spot { spotify::state(|s| (s.ended, s.failed)) } else { self.av.as_ref().map(|a| (a.ended(), a.error().is_some())).unwrap_or_default() };
        if failed {
            let name = self.queue[self.at].title.clone();
            let why = if self.spot { spotify::state(|s| s.why.clone()) } else { self.av.as_ref().and_then(|a| a.error()) };
            crate::logboek::write(&format!("nummer overgeslagen: {}", why.as_deref().unwrap_or("onbekend")));
            self.fails += 1;
            if self.fails > 3 || self.spot && spotify::state(|s| s.free) || self.queue.len() < 2 { self.stop() } else { self.next() }
            let why = why.map(|w| format!(" {w}")).unwrap_or_default();
            return Some(format!("“{name}” kan niet worden afgespeeld.{why}"));
        }
        if ended && (!self.spot || self.audio.ahead() < 0.05) {
            self.next();
        }
        None
    }
}
