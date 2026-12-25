//! Zelf bijwerken: kijkt bij GitHub of er een nieuwere versie is, haalt die op, controleert hem
//! en wisselt de app om. Op Windows via de installer, op een Mac door de app te vervangen.

use crate::net;
use sha2::{Digest, Sha256};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST: &str = "https://api.github.com/repos/timmmmmmmmn/mediacentrum/releases/latest";
const FILE: &str = if cfg!(windows) { "Mediacentrum-Setup.exe" } else { "Mediacentrum-mac.zip" };

#[derive(Clone)]
pub struct New {
    pub version: String,
    url: String,
    sha: String,
}
/// Wat er te melden is; de app haalt dit op en toont het onderin.
static NEWS: Mutex<Option<String>> = Mutex::new(None);
static FOUND: Mutex<Option<New>> = Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);
/// De nieuwe versie staat klaar: afsluiten, dan wordt er omgewisseld.
pub static READY: AtomicBool = AtomicBool::new(false);

fn say(s: impl Into<String>) {
    *NEWS.lock().unwrap() = Some(s.into());
}
pub fn news() -> Option<String> {
    NEWS.lock().unwrap().take()
}
/// Een gevonden versie, één keer: daarna is hij gemeld.
pub fn found() -> Option<New> {
    FOUND.lock().unwrap().take()
}
fn parts(v: &str) -> Vec<u32> {
    v.trim_start_matches('v').split('.').map(|p| p.parse().unwrap_or(0)).collect()
}
fn latest() -> Result<Option<New>, String> {
    // Alleen in testversies mag het adres anders zijn.
    let url = std::env::var("MC_UPDATE").ok().filter(|_| cfg!(debug_assertions)).unwrap_or(LATEST.into());
    let v = net::json(&url, "")?;
    let version = v["tag_name"].as_str().ok_or("er is nog geen uitgave")?.trim_start_matches('v').to_string();
    if parts(&version) <= parts(VERSION) {
        return Ok(None);
    }
    let a = v["assets"].as_array().and_then(|a| a.iter().find(|a| a["name"] == FILE)).ok_or("de nieuwe versie wordt nog gemaakt")?;
    let sha = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).ok_or("de controlecode ontbreekt")?;
    Ok(Some(New { version, url: a["browser_download_url"].as_str().unwrap_or("").into(), sha: sha.to_lowercase() }))
}
/// Kijken of er iets nieuws is. `asked`: de gebruiker vroeg erom, dus ook melden als er niets is.
pub fn check(asked: bool) {
    std::thread::spawn(move || match latest() {
        Ok(Some(n)) => *FOUND.lock().unwrap() = Some(n),
        Ok(None) if asked => say("Je hebt de nieuwste versie"),
        Err(e) if asked => say(format!("Controleren is niet gelukt: {e}")),
        _ => (),
    });
}
pub fn install(n: New) {
    if BUSY.swap(true, Relaxed) {
        return;
    }
    say(format!("Mediacentrum {} wordt opgehaald", n.version));
    std::thread::spawn(move || {
        match fetch(&n) {
            Ok(()) => READY.store(true, Relaxed),
            Err(e) => say(format!("Bijwerken is niet gelukt: {e}")),
        }
        BUSY.store(false, Relaxed);
    });
}
fn fetch(n: &New) -> Result<(), String> {
    let d = net::bytes(&n.url, "", 500 << 20)?;
    let sha: String = Sha256::digest(&d).iter().map(|b| format!("{b:02x}")).collect();
    if sha != n.sha {
        return Err("de download is beschadigd".into());
    }
    let dir = crate::store::sub("bijwerken");
    let e = |e: std::io::Error| e.to_string();
    std::fs::remove_dir_all(&dir).map_err(e)?;
    std::fs::create_dir_all(&dir).map_err(e)?;
    let f = dir.join(FILE);
    std::fs::write(&f, &d).map_err(e)?;
    swap(&dir, &f)
}
/// De installer wacht tot de app dicht is en opent daarna de nieuwe.
#[cfg(windows)]
fn swap(_: &std::path::Path, f: &std::path::Path) -> Result<(), String> {
    std::process::Command::new(f).args(["/S", "/OPNIEUW"]).spawn().map(|_| ()).map_err(|e| e.to_string())
}
#[cfg(not(windows))]
fn swap(dir: &std::path::Path, f: &std::path::Path) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let app = me.ancestors().find(|a| a.extension().is_some_and(|e| e == "app")).ok_or("de app staat niet in een .app")?;
    let ok = std::process::Command::new("/usr/bin/ditto").args(["-x", "-k"]).arg(f).arg(dir).status().is_ok_and(|s| s.success());
    let new = dir.join("Mediacentrum.app");
    if !ok || !new.join("Contents/MacOS/mediacentrum").exists() {
        return Err("de download is geen geldige app".into());
    }
    // De oude app gaat pas weg als de nieuwe op zijn plek staat; lukt dat niet, dan komt hij terug.
    const S: &str = r#"while kill -0 "$1" 2>/dev/null; do sleep 0.3; done
rm -rf "$2.oud"
if mv "$2" "$2.oud" && mv "$3" "$2"; then rm -rf "$2.oud"; else [ -e "$2" ] || mv "$2.oud" "$2"; fi
open "$2""#;
    std::process::Command::new("/bin/sh").args(["-c", S, "bijwerken", &std::process::id().to_string()]).arg(app).arg(&new).spawn().map(|_| ()).map_err(|e| e.to_string())
}
