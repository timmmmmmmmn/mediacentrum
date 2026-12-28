//! Een klein logboek (`logboek.txt`), zodat na te kijken is waarom iets niet wilde spelen.
//! Er komen geen webadressen of tokens in: daar kan een wachtwoord in staan.

use crate::store;
use std::io::Write;
use std::sync::Mutex;

struct Boek(Mutex<Option<std::fs::File>>);
static BOEK: Boek = Boek(Mutex::new(None));

impl log::Log for Boek {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Warn && (m.target().starts_with("librespot") || m.target().starts_with("mediacentrum"))
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            let t = r.args().to_string();
            write(&format!("{} {t}", r.target().split("::").next().unwrap_or("")));
            crate::spotify::heard(&t);
        }
    }
    fn flush(&self) {}
}

pub fn start() {
    let p = store::dir().join("logboek.txt");
    // Niet eindeloos laten groeien.
    if p.metadata().is_ok_and(|m| m.len() > 512 << 10) {
        let _ = std::fs::rename(&p, p.with_extension("oud.txt"));
    }
    *BOEK.0.lock().unwrap() = std::fs::OpenOptions::new().create(true).append(true).open(p).ok();
    let _ = log::set_logger(&BOEK).map(|_| log::set_max_level(log::LevelFilter::Warn));
    write(&format!("--- Mediacentrum {} op {}", env!("CARGO_PKG_VERSION"), std::env::consts::OS));
}

/// Het laatste stuk, om door te sturen.
pub fn tail() -> String {
    let t = std::fs::read(store::dir().join("logboek.txt")).map(|d| String::from_utf8_lossy(&d).into_owned()).unwrap_or_default();
    let l: Vec<&str> = t.lines().collect();
    l[l.len().saturating_sub(80)..].join("\n")
}

/// Woorden met een webadres erin worden weggelaten.
pub fn write(t: &str) {
    let t: Vec<&str> = t.split_whitespace().map(|w| if w.contains("://") || w.len() > 90 { "[weggelaten]" } else { w }).collect();
    let l = format!("{} {}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), t.join(" "));
    eprint!("{l}");
    if let Some(f) = &mut *BOEK.0.lock().unwrap() {
        let _ = f.write_all(l.as_bytes());
    }
}
