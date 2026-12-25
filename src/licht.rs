//! Het blauwe licht op de achtergrond, berekend uit een paar zachte vlekken (96 × 54 punten).
//! Een eigen `beeld/licht.rgb` in de gegevensmap gaat voor.

pub fn light() -> Vec<u8> {
    if let Some(d) = std::fs::read(crate::store::dir().join("beeld/licht.rgb")).ok().filter(|d| d.len() == 96 * 54 * 3) {
        return d.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
    }
    // midden x, midden y, breedte, hoogte, kleur erbij
    const SPOTS: [([f32; 4], [f32; 3]); 7] = [
        ([0.62, 0.30, 0.13, 0.30], [2.0, 15.0, 26.0]),
        ([0.74, 0.66, 0.20, 0.24], [3.0, 34.0, 48.0]),
        ([0.80, 0.80, 0.13, 0.07], [16.0, 40.0, 44.0]),
        ([0.42, 0.84, 0.34, 0.09], [9.0, 14.0, 30.0]),
        ([0.10, 0.66, 0.24, 0.16], [0.0, 10.0, 20.0]),
        ([1.02, 0.62, 0.10, 0.40], [10.0, 8.0, 22.0]),
        ([0.60, 1.02, 0.60, 0.06], [-8.0, -14.0, -22.0]),
    ];
    let mut out = Vec::with_capacity(96 * 54 * 4);
    for j in 0..54 {
        for i in 0..96 {
            let (x, y) = ((i as f32 + 0.5) / 96.0, (j as f32 + 0.5) / 54.0);
            let mut c = [7.0, 23.0 + 8.0 * y, 58.0 + 34.0 * y];
            for ([a, b, w, h], k) in SPOTS {
                let e = (-((x - a) / w).powi(2) - ((y - b) / h).powi(2)).exp();
                (0..3).for_each(|n| c[n] += k[n] * e);
            }
            out.extend(c.map(|v| v.clamp(0.0, 255.0) as u8));
            out.push(255);
        }
    }
    out
}
