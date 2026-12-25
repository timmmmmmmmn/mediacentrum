//! Internetradio via radio-browser.info, een open lijst met zenders.
use crate::bieb::{Station, busy, change, fail};
use crate::net;

pub fn find(q: &str) -> Result<Vec<Station>, String> {
    let u = if q.is_empty() { "https://de1.api.radio-browser.info/json/stations/search?countrycode=NL&order=votes&reverse=true&limit=120&hidebroken=true".to_string() } else { format!("https://de1.api.radio-browser.info/json/stations/search?name={}&order=votes&reverse=true&limit=40&hidebroken=true", net::enc(q)) };
    let v = net::json(&u, "")?;
    let mut seen = std::collections::HashSet::new();
    let t = |x: &serde_json::Value, k: &str| x[k].as_str().unwrap_or("").trim().to_string();
    Ok(v.as_array()
        .into_iter()
        .flatten()
        .map(|x| Station { name: t(x, "name"), url: t(x, "url_resolved"), logo: Some(t(x, "favicon")).filter(|l| l.starts_with("http")), tags: t(x, "tags").replace(',', ", ") })
        .filter(|s| s.url.starts_with("http") && !s.name.is_empty() && seen.insert(s.name.to_lowercase()))
        .collect())
}
pub fn load() {
    std::thread::spawn(|| {
        busy("radio", Some("Zenders worden opgehaald"));
        match find("") {
            Ok(l) => {
                change(|b| b.radio = l);
                busy("radio", None);
            }
            Err(e) => fail("radio", e),
        }
    });
}
