//! Foto's en video's uit Jottacloud, met een persoonlijk inlogtoken
//! (jottacloud.com → Instellingen → Beveiliging → Persoonlijk inlogtoken).

use crate::bieb::{self, Folder, Foto, busy, change, fail};
use crate::{net, store};
use base64::Engine;
use quick_xml::events::Event;
use serde_json::{Value, json};
use std::sync::Mutex;

const JFS: &str = "https://jfs.jottacloud.com/jfs";
static LOCK: Mutex<()> = Mutex::new(());

pub fn user() -> Option<String> {
    store::get("jotta")["user"].as_str().map(String::from)
}

fn ask(endpoint: &str, form: &[(&str, &str)]) -> Result<Value, String> {
    net::AGENT.post(endpoint).send_form(form).map_err(|e| match e {
        ureq::Error::Status(400 | 401, _) => "Dit inlogtoken werkt niet (meer). Een token werkt maar één keer; maak een nieuw token aan.".into(),
        e => net::why(e),
    })?.into_json().map_err(|e| e.to_string())
}
fn keep(endpoint: &str, user: &str, t: &Value) -> Result<String, String> {
    let a = t["access_token"].as_str().ok_or("Jottacloud gaf geen toegang")?;
    let old = store::get("jotta");
    let refresh = t["refresh_token"].as_str().or(old["refresh"].as_str()).unwrap_or("");
    store::set("jotta", json!({ "endpoint": endpoint, "user": user, "refresh": refresh, "access": a, "until": chrono::Utc::now().timestamp() + t["expires_in"].as_i64().unwrap_or(3600) - 120 }));
    Ok(a.into())
}

pub fn login(token: &str) -> Result<(), String> {
    let clean: String = token.chars().filter(|c| !c.is_whitespace()).collect();
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(clean.trim_end_matches('=').replace('+', "-").replace('/', "_")).map_err(|_| "Dit is geen geldig inlogtoken")?;
    let t: Value = serde_json::from_slice(&raw).map_err(|_| "Dit is geen geldig inlogtoken")?;
    let link = t["well_known_link"].as_str().filter(|l| l.starts_with("https://")).ok_or("Dit is geen geldig inlogtoken")?;
    let end = net::json(link, "")?["token_endpoint"].as_str().filter(|l| l.starts_with("https://")).ok_or("Jottacloud gaf geen inlogadres")?.to_string();
    let r = ask(&end, &[("client_id", "jottacli"), ("grant_type", "password"), ("password", t["auth_token"].as_str().unwrap_or("")), ("scope", "openid offline_access"), ("username", t["username"].as_str().unwrap_or(""))])?;
    let a = r["access_token"].as_str().unwrap_or("").to_string();
    let who = net::json("https://api.jottacloud.com/account/v1/customer", &a)?;
    keep(&end, who["username"].as_str().or(t["username"].as_str()).unwrap_or(""), &r)?;
    Ok(())
}
pub fn logout() {
    store::set("jotta", Value::Null);
    let _ = std::fs::remove_file(store::dir().join("jotta.json"));
    change(|b| b.cloud.clear());
}

/// Een geldig toegangstoken; vernieuwt het als het verlopen is.
pub fn access() -> Result<String, String> {
    let _l = LOCK.lock().unwrap();
    let j = store::get("jotta");
    let s = |k: &str| j[k].as_str().unwrap_or("");
    if j.is_null() {
        return Err("niet ingelogd".into());
    }
    if chrono::Utc::now().timestamp() < j["until"].as_i64().unwrap_or(0) {
        return Ok(s("access").into());
    }
    let r = ask(s("endpoint"), &[("client_id", "jottacli"), ("grant_type", "refresh_token"), ("refresh_token", s("refresh"))])?;
    keep(s("endpoint"), s("user"), &r)
}

pub fn url(path: &str, query: &str) -> String {
    let p: Vec<String> = path.split('/').filter(|x| !x.is_empty()).map(net::enc).collect();
    format!("{JFS}/{}/{}{query}", net::enc(&user().unwrap_or_default()), p.join("/"))
}

#[derive(Default)]
pub struct Listing {
    pub dirs: Vec<String>,
    pub files: Vec<Foto>,
}
fn jtime(s: &str) -> i64 {
    // "2026-07-15-T22:04:59Z"
    chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d-T%H:%M:%SZ").map(|d| d.and_utc().timestamp()).unwrap_or(0)
}
/// Leest een map (of de lijst met apparaten en hoofdmappen).
pub fn parse(xml: &[u8], base: &str) -> Listing {
    let mut r = quick_xml::Reader::from_reader(xml);
    let (mut out, mut buf) = (Listing::default(), vec![]);
    let (mut stack, mut file, mut alive) = (Vec::<String>::new(), None::<Foto>, false);
    let push_dir = |out: &mut Listing, n: String| out.dirs.push(format!("{base}/{n}"));
    loop {
        let ev = r.read_event_into(&mut buf);
        match ev {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
                let n = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                let at = |k: &[u8]| e.attributes().flatten().find(|a| a.key.as_ref() == k).map(|a| a.unescape_value().unwrap_or_default().into_owned());
                let parent = stack.last().map(String::as_str).unwrap_or("");
                let gone = at(b"deleted").is_some();
                if n == "folder" && parent == "folders" && !gone {
                    if let Some(x) = at(b"name") {
                        push_dir(&mut out, x);
                    }
                }
                if n == "file" && parent == "files" && !gone {
                    let name = at(b"name").unwrap_or_default();
                    let k = bieb::kind(&name);
                    if k == 'i' || k == 'v' {
                        file = Some(Foto { key: format!("jotta:{base}/{name}"), name: name.rsplit_once('.').map(|x| x.0.to_string()).unwrap_or(name), video: k == 'v', ..Default::default() });
                        alive = false;
                    }
                }
                if matches!(ev, Ok(Event::Start(_))) {
                    stack.push(n);
                }
            }
            Ok(Event::Text(t)) => {
                let t = t.decode().unwrap_or_default().into_owned();
                let d = stack.len();
                let (tag, up) = (stack.last().map(String::as_str).unwrap_or(""), if d > 1 { stack[d - 2].as_str() } else { "" });
                if tag == "name" && (up == "device" || up == "mountPoint") && stack.iter().any(|s| s == "devices" || s == "mountPoints") {
                    push_dir(&mut out, t);
                } else if let (Some(f), "currentRevision") = (&mut file, up) {
                    match tag {
                        "state" => alive = t == "COMPLETED",
                        "size" => f.size = t.parse().unwrap_or(0),
                        "created" if f.date == 0 => f.date = jtime(&t),
                        _ => {}
                    }
                }
            }
            Ok(Event::End(_)) => {
                if stack.pop().as_deref() == Some("file") {
                    if let Some(f) = file.take().filter(|_| alive) {
                        out.files.push(f);
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    out
}
fn list(path: &str) -> Result<Listing, String> {
    Ok(parse(&net::bytes(&url(path, ""), &access()?, 200 << 20)?, path))
}

/// Alle mappen doorlopen en alleen die met foto's of video's laten zien.
pub fn load(force: bool) {
    if user().is_none() {
        return;
    }
    std::thread::spawn(move || {
        let cache = store::dir().join("jotta.json");
        if let Some(l) = std::fs::read(&cache).ok().and_then(|d| serde_json::from_slice::<Vec<Folder>>(&d).ok()) {
            change(|b| b.cloud = l);
            let old = cache.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_none_or(|e| e.as_secs() > 6 * 3600);
            if !old && !force {
                return;
            }
        }
        busy("jotta", Some("Jottacloud wordt doorzocht"));
        let mut out: Vec<Folder> = vec![];
        let mut wave = match list("") {
            Ok(l) => l.dirs,
            Err(e) => return fail("jotta", e),
        };
        let mut depth = 0;
        while !wave.is_empty() && depth < 14 {
            let mut next = vec![];
            for part in wave.chunks(8) {
                let got: Vec<_> = std::thread::scope(|s| part.iter().map(|p| s.spawn(move || (p, list(p)))).collect::<Vec<_>>().into_iter().filter_map(|h| h.join().ok()).collect());
                for (p, l) in got {
                    let Ok(l) = l else { continue };
                    next.extend(l.dirs.into_iter().filter(|d| !["Trash", "Latest", "Links", "Shared"].iter().any(|x| depth <= 1 && d.ends_with(&format!("/{x}")))));
                    if !l.files.is_empty() {
                        let mut items = l.files;
                        items.sort_by_key(|f| f.date);
                        out.push(Folder { id: format!("jotta:{p}"), name: p.rsplit('/').next().unwrap_or("").into(), cloud: true, date: items.last().map(|f| f.date).unwrap_or(0), items });
                    }
                }
            }
            out.sort_by_cached_key(|f| f.name.to_lowercase());
            let l = out.clone();
            change(|b| b.cloud = l);
            wave = next;
            depth += 1;
        }
        store::write_private(&cache, &serde_json::to_vec(&out).unwrap_or_default());
        busy("jotta", None);
    });
}
