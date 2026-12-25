# Mediacentrum

Een moderne versie van het mediacentrum dat vroeger in Windows zat, helemaal opnieuw gemaakt in Rust. Voor Windows en Mac.

**Downloaden:** [mediacentrum.timvanbergen.nl](https://mediacentrum.timvanbergen.nl) of bij [Releases](https://github.com/timmmmmmmmn/mediacentrum/releases/latest)

- **Muziek**: je Spotify-bibliotheek (Premium nodig) en muziek op je computer
- **Afbeeldingen en video's**: uit je eigen mappen en uit Jottacloud, met diavoorstellingen
- **Tv en films**: via je eigen IPTV-abonnement, met gids, opnemen en pauzeren
- Werkt met muis, toetsenbord en afstandsbediening
- Werkt zichzelf bij

## Zelf bouwen

Nodig: Rust en FFmpeg 9 (met headers).

- Mac: `brew install ffmpeg`, daarna `./mac/bouw.sh`
- Windows: zet `FFMPEG_DIR` op een map met een gedeelde FFmpeg-bouw en draai `cargo build --release`. De installer staat in `windows/installer.nsi`.

`mediacentrum --proef script.txt map` speelt een script af zonder venster en bewaart schermafbeeldingen (zie `windows/proef.txt`).

## Eigen plaatjes en geluiden

In de gegevensmap (`%APPDATA%\Mediacentrum` of `~/Library/Application Support/Mediacentrum`) kun je zelf neerzetten:

- `beeld/knop.png` en `beeld/knop-grijs.png`: de ronde knop linksboven
- `geluiden/klik.wav`, `geluiden/kies.wav` en `geluiden/terug.wav`: de geluiden bij het navigeren

## Goed om te weten

Dit is een eigen project en hoort niet bij Microsoft, Spotify of Jottacloud. Er zitten geen logo's, lettertypen of geluiden van Microsoft in. Tv-zenders en films zitten er niet bij; daarvoor heb je een eigen abonnement nodig. Zie [LICENTIES.txt](LICENTIES.txt) voor de gebruikte onderdelen.
