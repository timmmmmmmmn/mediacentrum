//! Pictogrammen als vectorpaden op 24×24. `f:` is gevuld, `s1.5:` is een lijn; `O x y r` is een cirkel.

use tiny_skia::{FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Stroke, Transform};

fn src(n: &str) -> &'static str {
    match n {
        "play" => "f:M7 4.5 L19 12 L7 19.5Z",
        "pause" => "f:M6.5 4.5H10V19.5H6.5Z M14 4.5H17.5V19.5H14Z",
        "stop" => "f:M6 6H18V18H6Z",
        "prev" => "f:M4 5H6.6V19H4Z M20 5V19L8 12Z",
        "next" => "f:M17.4 5H20V19H17.4Z M4 5L16 12L4 19Z",
        "rew" => "f:M12.5 5.5V18.5L2 12Z M22.5 5.5V18.5L12 12Z",
        "ffw" => "f:M11.5 5.5L22 12L11.5 18.5Z M1.5 5.5L12 12L1.5 18.5Z",
        "rec" => "f:O12 12 6.5",
        "list" => "f:M3 4.5H6V7.5H3Z M8.5 4.5H21V7.5H8.5Z M3 10.5H6V13.5H3Z M8.5 10.5H21V13.5H8.5Z M3 16.5H6V19.5H3Z M8.5 16.5H21V19.5H8.5Z",
        "minus" => "f:M5 10.2H19V13.8H5Z",
        "plus" => "f:M10.2 5H13.8V10.2H19V13.8H13.8V19H10.2V13.8H5V10.2H10.2Z",
        "vol" => "f:M2 9H6L12 4V20L6 15H2Z|s1.8:M15 8.5C17 10.5 17 13.5 15 15.5 M17.8 5.8C21.4 9.3 21.4 14.7 17.8 18.2",
        "mute" => "f:M2 9H6L12 4V20L6 15H2Z|s2:M15 9L21 15 M21 9L15 15",
        "min" => "f:M4 14H20V18H4Z",
        "max" => "s2.4:M4 8H15V19H4Z M9 8V4.5H20V14H15",
        "window" => "s2.4:M4 5H20V19H4Z",
        "close" => "s3:M5 5L19 19 M19 5L5 19",
        "back" => "f:M11 3.5L2.5 12L11 20.5V15H21.5V9H11Z",
        "star" => "f:M12 1.8L14.9 8.6L22.2 9.2L16.7 14L18.3 21.2L12 17.4L5.7 21.2L7.3 14L1.8 9.2L9.1 8.6Z",
        "search" => "s2.6:O9.8 9.8 6.6|s4:M15.2 15.2L21 21",
        "radio" => "f:M0 9.5H3V14.5H0Z M3.6 9H7.6V15H3.6Z M8.2 8H15.8V16H8.2Z M16.4 9H20.4V15H16.4Z M21 9.5H24V14.5H21Z",
        "disc" => "e:O12 12 10 O12 12 2.4|s0.8:O12 12 4.6",
        "tiles" => "f:M1 6H6.6V11.6H1Z M7.3 6H12.9V11.6H7.3Z M13.6 6H19.2V11.6H13.6Z M19.9 6H23V11.6H19.9Z M1 12.4H6.6V18H1Z M7.3 12.4H12.9V18H7.3Z M13.6 12.4H19.2V18H13.6Z M19.9 12.4H23V18H19.9Z",
        "shuffle" => "s2:M2 7H6L15 17H20 M2 17H6L8.5 14.3 M12.4 9.8L15 7H20 M17.5 4L20.7 7L17.5 10 M17.5 14L20.7 17L17.5 20",
        "repeat" => "s2:M4 11V7H18 M15 4L18.4 7L15 10 M20 13V17H6 M9 14L5.6 17L9 20",
        "check" => "s3.2:M5 12.5L10 17.5L19.5 6.5",
        "gear" => "e:M10.3 1.5H13.7L14.3 4.6L16.6 5.6L19.2 3.8L21.6 6.2L19.8 8.8L20.8 11.1L23.5 11.7V14.1L20.8 14.7L19.8 17L21.6 19.6L19.2 22L16.6 20.2L14.3 21.2L13.7 23.5H10.3L9.7 21.2L7.4 20.2L4.8 22L2.4 19.6L4.2 17L3.2 14.7L0.5 14.1V11.7L3.2 11.1L4.2 8.8L2.4 6.2L4.8 3.8L7.4 5.6L9.7 4.6Z O12 12.9 4",
        "power" => "s1.2:M1.5 4C1.5 2.5 2.5 1.5 4 1.5H20C21.5 1.5 22.5 2.5 22.5 4V20C22.5 21.5 21.5 22.5 20 22.5H4C2.5 22.5 1.5 21.5 1.5 20Z|s1.6:O12 12 6.2|f:M11.1 8.5H12.9V15.5H11.1Z",
        "sync" => "s1.2:O12 12 10.8|s2.4:M6.4 11.5C6.8 8 10 6 13.2 6.9C14.6 7.3 15.6 8.1 16.3 9.2 M17.6 12.5C17.2 16 14 18 10.8 17.1C9.4 16.7 8.4 15.9 7.7 14.8|f:M18.6 6V11.4H13.2Z M5.4 18V12.6H10.8Z",
        "alone" => "s1.2:O12 12 10.8|f:M9 6.5L17.5 12L9 17.5Z M15.5 17.5H23V23.5H15.5Z|s1.4:M17.2 17.5V16C17.2 13.6 21.3 13.6 21.3 16V17.5",
        "tv" => "s1.6:M2 4H22V17H2Z|f:M7 19.5H17V21H7Z",
        "guide" => "f:M2 4H7V8H2Z M8 4H22V8H8Z M2 9.5H7V13.5H2Z M8 9.5H14V13.5H8Z M15 9.5H22V13.5H15Z M2 15H7V19H2Z M8 15H17V19H8Z M18 15H22V19H18Z",
        "folder" => "f:M2 5H9L11 7.5H22V20H2Z",
        "photo" => "s1.6:M2 4H22V20H2Z|f:M4 18L9.5 10.5L13 15L15.5 12.5L20 18Z O16.5 8.5 1.8",
        "note" => "f:M9 4L20 2V5.6L11 7.3V17.8H9Z O7.6 18 3.4 O16.6 16 3.4 M18 4H20V16H18Z",
        "film" => "e:M2 4H22V20H2Z M4 6H6V8H4Z M4 11H6V13H4Z M4 16H6V18H4Z M18 6H20V8H18Z M18 11H20V13H18Z M18 16H20V18H18Z M8 6H16V11H8Z M8 13H16V18H8Z",
        "chev-l" => "s3.4:M15.5 4L7.5 12L15.5 20",
        "chev-r" => "s3.4:M8.5 4L16.5 12L8.5 20",
        "chev-d" => "s3.6:M3 8L12 16.5L21 8",
        "chev-u" => "s3.6:M3 16L12 7.5L21 16",
        "user" => "f:O12 8 4.6 M3 21.5C3 16 7 14 12 14C17 14 21 16 21 21.5Z",
        "cloud" => "f:M6.5 19C3.5 19 1.5 17 1.5 14.4C1.5 12 3.2 10.2 5.4 9.9C6 6.7 8.6 4.5 11.8 4.5C15 4.5 17.6 6.7 18.2 9.8C20.8 9.9 22.5 11.8 22.5 14.3C22.5 17 20.4 19 17.8 19Z",
        "lock" => "f:M5 10.5H19V22H5Z|s2:M8 10.5V7C8 4.5 9.7 3 12 3C14.3 3 16 4.5 16 7V10.5",
        "wave" => "s2:M1 12H4L6 6L9.5 19L13 3L16 16L18 12H23",
        "orb" => "f:M8.2 5L19.4 12L8.2 19Z",
        "clock" => "s2:O12 12 9.6 M12 6V12.4L16.4 15",
        "sun" => "f:O12 12 5|s2:M12 1.5V4.5 M12 19.5V22.5 M1.5 12H4.5 M19.5 12H22.5 M4.6 4.6L6.7 6.7 M17.3 17.3L19.4 19.4 M4.6 19.4L6.7 17.3 M17.3 6.7L19.4 4.6",
        "rain" => "f:M6.5 14.5C3.8 14.5 2 12.8 2 10.6C2 8.5 3.5 7 5.5 6.7C6 4 8.4 2 11.4 2C14.4 2 16.8 4 17.4 6.8C19.8 6.9 21.5 8.5 21.5 10.7C21.5 13 19.6 14.5 17.4 14.5Z|s2:M8 17L6.8 21 M12.5 17L11.3 21 M17 17L15.8 21",
        _ => "s2:M3 3H21V21H3Z",
    }
}

fn path(d: &str) -> Option<Path> {
    let mut b = PathBuilder::new();
    let mut t: Vec<String> = vec![];
    let mut cur = String::new();
    for ch in d.chars() {
        if ch.is_ascii_alphabetic() || ch == ' ' || ch == ',' {
            if !cur.is_empty() {
                t.push(std::mem::take(&mut cur));
            }
            if ch.is_ascii_alphabetic() {
                t.push(ch.to_string());
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        t.push(cur);
    }
    let (mut i, mut c, mut x, mut y) = (0, 'M', 0.0f32, 0.0f32);
    while i < t.len() {
        if t[i].chars().next()?.is_ascii_alphabetic() {
            c = t[i].chars().next()?;
            i += 1;
            if c == 'Z' {
                b.close();
                continue;
            }
        }
        let n = |k: usize| t.get(i + k).and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
        match c {
            'M' => {
                (x, y) = (n(0), n(1));
                b.move_to(x, y);
                i += 2;
                c = 'L';
            }
            'L' => {
                (x, y) = (n(0), n(1));
                b.line_to(x, y);
                i += 2;
            }
            'H' => {
                x = n(0);
                b.line_to(x, y);
                i += 1;
            }
            'V' => {
                y = n(0);
                b.line_to(x, y);
                i += 1;
            }
            'C' => {
                b.cubic_to(n(0), n(1), n(2), n(3), n(4), n(5));
                (x, y) = (n(4), n(5));
                i += 6;
            }
            'O' => {
                b.push_circle(n(0), n(1), n(2));
                i += 3;
            }
            _ => i += 1,
        }
    }
    b.finish()
}

pub fn raster(name: &str, size: u32) -> Vec<u8> {
    let mut p = Pixmap::new(size, size).unwrap();
    let mut paint = Paint::default();
    paint.set_color_rgba8(255, 255, 255, 255);
    let k = size as f32 / 24.0;
    let tf = Transform::from_scale(k, k);
    for part in src(name).split('|') {
        let (mode, d) = part.split_once(':').unwrap();
        let Some(path) = path(d) else { continue };
        match mode {
            "f" => p.fill_path(&path, &paint, FillRule::Winding, tf, None),
            "e" => p.fill_path(&path, &paint, FillRule::EvenOdd, tf, None),
            _ => {
                let s = Stroke { width: mode[1..].parse().unwrap_or(1.0), line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
                p.stroke_path(&path, &paint, &s, tf, None)
            }
        }
    }
    p.pixels().iter().map(|c| c.alpha()).collect()
}
