//! Tv opnemen: gepland (via de gids) of meteen, op de achtergrond.

use crate::bieb::{self, change};
use crate::store;
use crate::ui::now;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
use std::sync::{Arc, LazyLock, Mutex};

static BUSY: LazyLock<Mutex<HashMap<String, Arc<AtomicI32>>>> = LazyLock::new(Default::default);

fn id(url: &str, start: i64) -> String {
    format!("{start}|{url}")
}
pub fn planned() -> Vec<Value> {
    store::get("opnames").as_array().cloned().unwrap_or_default()
}
pub fn is_planned(url: &str, start: i64) -> bool {
    planned().iter().any(|p| p["url"] == url && p["start"] == start)
}
pub fn active(url: &str, start: i64) -> bool {
    BUSY.lock().unwrap().contains_key(&id(url, start))
}
pub fn count() -> usize {
    BUSY.lock().unwrap().len()
}
pub fn plan(title: &str, channel: &str, url: &str, start: i64, stop: i64) {
    let mut l = planned();
    l.push(json!({ "title": title, "channel": channel, "url": url, "start": start, "stop": stop }));
    l.sort_by_key(|p| p["start"].as_i64());
    store::set("opnames", json!(l));
    change(|_| ());
}
pub fn cancel(url: &str, start: i64) {
    let l: Vec<Value> = planned().into_iter().filter(|p| !(p["url"] == url && p["start"] == start)).collect();
    store::set("opnames", json!(l));
    if let Some(s) = BUSY.lock().unwrap().remove(&id(url, start)) {
        s.store(1, Relaxed);
    }
    change(|_| ());
}
pub fn stop_all() {
    for (_, s) in BUSY.lock().unwrap().drain() {
        s.store(1, Relaxed);
    }
}
pub fn file(title: &str) -> String {
    let safe: String = title.chars().map(|c| if c.is_alphanumeric() || " -_.,()".contains(c) { c } else { ' ' }).take(80).collect();
    bieb::rec_dir().join(format!("{} {}.mkv", safe.trim(), chrono::Local::now().format("%Y-%m-%d %H.%M"))).to_string_lossy().into_owned()
}

/// Elke seconde: begint er iets, of is iets voorbij?
pub fn tick() {
    let t = now();
    let l = planned();
    if l.iter().any(|p| p["stop"].as_i64().unwrap_or(0) + 60 < t) {
        store::set("opnames", json!(l.iter().filter(|p| p["stop"].as_i64().unwrap_or(0) + 60 >= t).collect::<Vec<_>>()));
        change(|_| ());
    }
    for p in l {
        let (start, stop) = (p["start"].as_i64().unwrap_or(0), p["stop"].as_i64().unwrap_or(0));
        let (url, title) = (p["url"].as_str().unwrap_or("").to_string(), p["title"].as_str().unwrap_or("Opname").to_string());
        let key = id(&url, start);
        // Een halve minuut eerder beginnen en iets langer doorgaan.
        if t < start - 30 || t > stop || BUSY.lock().unwrap().contains_key(&key) {
            continue;
        }
        let s: Arc<AtomicI32> = Arc::default();
        BUSY.lock().unwrap().insert(key.clone(), s.clone());
        std::thread::spawn(move || {
            while s.load(Relaxed) == 0 && now() < stop {
                let _ = crate::av::record(&url, &file(&title), &title, stop + 60, s.clone());
                std::thread::sleep(std::time::Duration::from_secs(3));
            }
            BUSY.lock().unwrap().remove(&key);
            bieb::scan_recordings();
        });
    }
}
