//! Instellingen en logins, in één bestand dat alleen jij kunt lezen.

use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

pub fn dir() -> PathBuf {
    if let Ok(d) = std::env::var("MC_DIR") {
        let _ = std::fs::create_dir_all(&d);
        return d.into();
    }
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_else(|_| ".".into());
    let base = if cfg!(target_os = "macos") {
        PathBuf::from(home).join("Library/Application Support")
    } else if cfg!(windows) {
        std::env::var("APPDATA").map(PathBuf::from).unwrap_or(home.into())
    } else {
        PathBuf::from(home).join(".local/share")
    };
    let d = base.join("Mediacentrum");
    let _ = std::fs::create_dir_all(&d);
    d
}
pub fn sub(name: &str) -> PathBuf {
    let d = dir().join(name);
    let _ = std::fs::create_dir_all(&d);
    d
}
pub fn home(name: &str) -> PathBuf {
    PathBuf::from(std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_else(|_| ".".into())).join(name)
}

static DATA: LazyLock<Mutex<Value>> = LazyLock::new(|| {
    let v = std::fs::read(dir().join("instellingen.json")).ok().and_then(|d| serde_json::from_slice::<Value>(&d).ok()).filter(|v| v.is_object());
    Mutex::new(v.unwrap_or_else(|| json!({})))
});

/// Schrijft naast het oude bestand en wisselt dan om, met rechten alleen voor de eigenaar.
pub fn write_private(p: &std::path::Path, d: &[u8]) {
    let tmp = p.with_extension("nieuw");
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let ok = o.open(&tmp).and_then(|mut f| std::io::Write::write_all(&mut f, d)).is_ok();
    if ok {
        let _ = std::fs::rename(&tmp, p);
    }
}

pub fn get(k: &str) -> Value {
    DATA.lock().unwrap().get(k).cloned().unwrap_or(Value::Null)
}
pub fn set(k: &str, v: Value) {
    let mut d = DATA.lock().unwrap();
    d[k] = v;
    write_private(&dir().join("instellingen.json"), &serde_json::to_vec_pretty(&*d).unwrap_or_default());
}
pub fn text(k: &str) -> String {
    get(k).as_str().unwrap_or("").to_string()
}
pub fn flag(k: &str, standard: bool) -> bool {
    get(k).as_bool().unwrap_or(standard)
}
pub fn num(k: &str, standard: f64) -> f64 {
    get(k).as_f64().unwrap_or(standard)
}
pub fn list(k: &str) -> Vec<String> {
    get(k).as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}
/// Iets aan of uit een lijst zetten; geeft terug of het er nu in staat.
pub fn toggle(k: &str, item: &str) -> bool {
    let mut l = list(k);
    let on = !l.iter().any(|x| x == item);
    if on { l.push(item.into()) } else { l.retain(|x| x != item) }
    set(k, json!(l));
    on
}
