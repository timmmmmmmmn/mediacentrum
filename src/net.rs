//! Webverzoeken.
use serde_json::Value;
use std::io::Read;
use std::sync::LazyLock;
use std::time::Duration;

pub static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(12)).timeout_read(Duration::from_secs(45)).user_agent(crate::av::UA).build());

pub fn why(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(c, _) => format!("de server antwoordde {c}"),
        // De url niet noemen: daar kan een wachtwoord in staan.
        ureq::Error::Transport(t) => format!("geen verbinding ({})", t.kind()),
    }
}
pub fn bytes(url: &str, auth: &str, max: u64) -> Result<Vec<u8>, String> {
    let mut r = AGENT.get(url);
    if !auth.is_empty() {
        r = r.set("Authorization", &format!("Bearer {auth}"));
    }
    let mut d = vec![];
    r.call().map_err(why)?.into_reader().take(max).read_to_end(&mut d).map_err(|e| e.to_string())?;
    Ok(d)
}
pub fn json(url: &str, auth: &str) -> Result<Value, String> {
    serde_json::from_slice(&bytes(url, auth, 400 << 20)?).map_err(|_| "onbegrijpelijk antwoord van de server".into())
}
pub fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
