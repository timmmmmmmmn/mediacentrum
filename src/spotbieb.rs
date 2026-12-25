//! Je Spotify-bibliotheek via dezelfde verbinding als het afspelen: in een paar grote pakketten,
//! zonder de openbare web-API (die vraagt al snel om wachttijd).

use crate::bieb::{T, Track};
use librespot::core::session::Session;
use librespot::core::SpotifyId;
use librespot::protocol::extended_metadata::{BatchedEntityRequest, EntityRequest, ExtensionQuery};
use librespot::protocol::extension_kind::ExtensionKind;
use librespot::protocol::metadata as pb;
use librespot::protocol::playlist4_external::SelectedListContent;
use protobuf::{EnumOrUnknown, Message};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

type R<X> = Result<X, String>;

fn varint(mut n: u64, o: &mut Vec<u8>) {
    while n > 127 {
        o.push(n as u8 | 128);
        n >>= 7;
    }
    o.push(n as u8);
}
fn read_varint(b: &mut &[u8]) -> Option<u64> {
    let mut n = 0u64;
    for i in 0..10 {
        let (&c, rest) = b.split_first()?;
        *b = rest;
        n |= ((c & 127) as u64) << (7 * i);
        if c < 128 {
            return Some(n);
        }
    }
    None
}
/// Alle velden van een protobuf-bericht: nummer, getal, bytes.
fn fields(mut b: &[u8]) -> Vec<(u64, u64, &[u8])> {
    let mut out = vec![];
    while !b.is_empty() {
        let Some(k) = read_varint(&mut b) else { break };
        match k & 7 {
            0 => match read_varint(&mut b) {
                Some(n) => out.push((k >> 3, n, &b[..0])),
                None => break,
            },
            2 => {
                let Some(n) = read_varint(&mut b).map(|n| n as usize).filter(|n| *n <= b.len()) else { break };
                out.push((k >> 3, 0, &b[..n]));
                b = &b[n..];
            }
            w => {
                let n = if w == 1 { 8 } else { 4 };
                if b.len() < n {
                    break;
                }
                b = &b[n..];
            }
        }
    }
    out
}

/// Bewaarde nummers en albums: (uri, wanneer bewaard).
async fn collection(s: &Session) -> R<Vec<(String, i64)>> {
    let user = s.username();
    let mut out = vec![];
    let mut next = String::new();
    for _ in 0..200 {
        let mut b = vec![];
        for (n, v) in [(1u8, user.as_str()), (2, "collection"), (3, next.as_str())] {
            if !v.is_empty() {
                b.push(n << 3 | 2);
                varint(v.len() as u64, &mut b);
                b.extend(v.as_bytes());
            }
        }
        b.push(4 << 3);
        varint(300, &mut b);
        let r = post(s, "/collection/v2/paging", "application/vnd.collection-v2.spotify.proto", &b).await?;
        next.clear();
        for (n, _, d) in fields(&r) {
            match n {
                1 => {
                    let (mut uri, mut at, mut gone) = (String::new(), 0, false);
                    for (n, v, d) in fields(d) {
                        match n {
                            1 => uri = String::from_utf8_lossy(d).into(),
                            2 => at = v as i64,
                            3 => gone = v == 1,
                            _ => (),
                        }
                    }
                    if !gone {
                        out.push((uri, at));
                    }
                }
                2 => next = String::from_utf8_lossy(d).into(),
                _ => (),
            }
        }
        if next.is_empty() {
            break;
        }
    }
    Ok(out)
}

async fn post(s: &Session, path: &str, kind: &'static str, body: &[u8]) -> R<Vec<u8>> {
    let mut h = http::HeaderMap::new();
    h.insert("content-type", http::HeaderValue::from_static(kind));
    h.insert("accept", http::HeaderValue::from_static(kind));
    let r = tokio::time::timeout(Duration::from_secs(40), s.spclient().request(&http::Method::POST, path, Some(h), Some(body))).await;
    Ok(r.map_err(|_| "Spotify antwoordt niet".to_string())?.map_err(|e| e.to_string())?.to_vec())
}

/// Gegevens van veel nummers of albums tegelijk.
async fn many<M: Message>(s: &Session, uris: &[String], kind: ExtensionKind, step: &(dyn Fn(usize) + Sync)) -> R<HashMap<String, M>> {
    let mut out = HashMap::new();
    for l in uris.chunks(200) {
        let req = BatchedEntityRequest {
            entity_request: l.iter().map(|u| EntityRequest { entity_uri: u.clone(), query: vec![ExtensionQuery { extension_kind: EnumOrUnknown::new(kind), ..Default::default() }], ..Default::default() }).collect(),
            ..Default::default()
        };
        let mut tries = 0;
        let r = loop {
            let r = tokio::time::timeout(Duration::from_secs(40), s.spclient().get_extended_metadata(req.clone())).await;
            tries += 1;
            match r {
                Ok(Ok(r)) => break r,
                Ok(Err(e)) if tries == 3 => return Err(e.to_string()),
                Err(_) if tries == 3 => return Err("Spotify antwoordt niet".into()),
                _ => tokio::time::sleep(Duration::from_secs(4 * tries)).await,
            }
        };
        for a in r.extended_metadata {
            for d in a.extension_data {
                if let Some(m) = d.extension_data.as_ref().and_then(|x| M::parse_from_bytes(&x.value).ok()) {
                    out.insert(d.entity_uri.clone(), m);
                }
            }
        }
        step(out.len());
    }
    Ok(out)
}

fn uri(kind: &str, gid: &[u8]) -> Option<String> {
    Some(format!("spotify:{kind}:{}", SpotifyId::from_raw(gid).ok()?.to_base62().ok()?))
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn track(id: &str, t: &pb::Track, added: i64) -> T {
    let names = |a: &[pb::Artist]| a.iter().map(|a| a.name()).collect::<Vec<_>>().join(", ");
    let al = t.album.get_or_default();
    let art = al.cover_group.get_or_default().image.iter().max_by_key(|i| i.width()).map(|i| format!("https://i.scdn.co/image/{}", hex(i.file_id())));
    Arc::new(Track {
        id: id.into(),
        title: t.name().into(),
        artist: names(&t.artist),
        album: al.name().into(),
        album_artist: names(&al.artist),
        year: al.date.get_or_default().year(),
        no: t.number() + (t.disc_number().max(1) - 1) * 100,
        dur: t.duration() as f64 / 1000.0,
        art,
        added,
        ..Default::default()
    })
}

/// Een lijst nummers op volgorde.
pub async fn tracks(s: &Session, l: &[(String, i64)], step: &(dyn Fn(usize) + Sync)) -> R<Vec<T>> {
    let ids: Vec<String> = l.iter().map(|x| x.0.clone()).collect();
    let m = many::<pb::Track>(s, &ids, ExtensionKind::TRACK_V4, step).await?;
    Ok(l.iter().filter_map(|(u, at)| Some(track(u, m.get(u)?, *at))).collect())
}

/// Zoeken in alles van Spotify.
pub async fn search(s: &Session, q: &str) -> R<Vec<T>> {
    let q = q.split_whitespace().map(crate::net::enc).collect::<Vec<_>>().join("+");
    let c = tokio::time::timeout(Duration::from_secs(15), s.spclient().get_context(&format!("spotify:search:{q}"))).await.map_err(|_| "Spotify antwoordt niet")?.map_err(|e| e.to_string())?;
    let l: Vec<(String, i64)> = c.pages.iter().flat_map(|p| &p.tracks).filter_map(|t| t.uri.clone()).filter(|u| u.starts_with("spotify:track:")).take(12).map(|u| (u, 0)).collect();
    tracks(s, &l, &|_| ()).await
}

pub async fn library(s: &Session, say: &(dyn Fn(&str) + Sync)) -> R<(Vec<T>, Vec<Value>)> {
    let saved = collection(s).await?;
    let albums: Vec<String> = saved.iter().filter(|x| x.0.starts_with("spotify:album:")).map(|x| x.0.clone()).collect();
    let mut list: Vec<(String, i64)> = saved.iter().filter(|x| x.0.starts_with("spotify:track:")).cloned().collect();
    let mut seen: std::collections::HashSet<String> = list.iter().map(|x| x.0.clone()).collect();
    let info = many::<pb::Album>(s, &albums, ExtensionKind::ALBUM_V4, &|_| ()).await?;
    for (u, at) in saved.iter().filter(|x| x.0.starts_with("spotify:album:")) {
        for t in info.get(u).iter().flat_map(|a| &a.disc).flat_map(|d| &d.track) {
            if let Some(u) = uri("track", t.gid()).filter(|u| seen.insert(u.clone())) {
                list.push((u, *at));
            }
        }
    }
    let n = list.len();
    let all = tracks(s, &list, &|i| say(&format!("Je Spotify-bibliotheek wordt opgehaald: {i} van {n} nummers"))).await?;
    if all.is_empty() && n > 0 {
        return Err("Spotify gaf geen nummers terug".into());
    }
    Ok((all, playlists(s).await?))
}

async fn playlists(s: &Session) -> R<Vec<Value>> {
    let mut out = vec![];
    let mut from = 0;
    loop {
        let r = tokio::time::timeout(Duration::from_secs(40), s.spclient().get_rootlist(from, Some(200))).await.map_err(|_| "Spotify antwoordt niet")?.map_err(|e| e.to_string())?;
        let l = SelectedListContent::parse_from_bytes(&r).map_err(|e| e.to_string())?;
        let c = l.contents.get_or_default();
        for (i, m) in c.items.iter().zip(&c.meta_items) {
            let Some(id) = i.uri().strip_prefix("spotify:playlist:") else { continue };
            let a = m.attributes.get_or_default();
            if a.name().is_empty() {
                continue;
            }
            let art = a.picture_size.iter().map(|p| p.url()).find(|u| u.starts_with("https")).map(String::from).or_else(|| (a.picture().len() == 20).then(|| format!("https://i.scdn.co/image/{}", hex(a.picture()))));
            out.push(json!({ "name": a.name(), "id": id, "art": art, "count": m.length() }));
        }
        from += c.items.len();
        if c.items.is_empty() || from >= l.length() as usize {
            return Ok(out);
        }
    }
}
