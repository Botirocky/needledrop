# Zengő

Zenelejátszó Linuxra és Windowsra, Rustban írva. A hangszínszabályzó görbéjét közvetlenül az élő spektrumon húzod, két analóg VU-mérő pedig mutatja, mennyire hajtod meg a hangot.

![A Zengő főablaka](docs/zengo.png)

## Telepítés

**Windows:** töltsd le és indítsd el a [zengo-telepito-windows-x86_64.exe](https://github.com/Botirocky/zengo/releases/latest/download/zengo-telepito-windows-x86_64.exe) fájlt. Rendszergazdai jog nem kell hozzá. A telepítő nincs digitálisan aláírva, ezért a SmartScreen rákérdezhet: További információ, majd Futtatás mindenképpen.

**Linux, bármelyik disztró:**

```sh
curl -fsSL https://github.com/Botirocky/zengo/releases/latest/download/telepit.sh | sh
```

A saját mappádba (`~/.local`) települ, root nélkül. Eltávolítás:

```sh
curl -fsSL https://github.com/Botirocky/zengo/releases/latest/download/telepit.sh | sh -s -- --torol
```

**Debian, Ubuntu, Mint:** [zengo-linux-amd64.deb](https://github.com/Botirocky/zengo/releases/latest/download/zengo-linux-amd64.deb), majd `sudo apt install ./zengo-linux-amd64.deb`

## Mit tud

- **10 sávos EQ**, sávonként ±12 dB, nyolc kész beállítással. A pontokat húzd, görgesd, dupla kattintás nullázza.
- **Előerősítés és limiter:** a limiter megfogja a csúcsokat, így kiemelésnél sem torzít.
- **Tér:** a sztereó szélesség 0-tól (mono) 200%-ig.
- **Eredeti hang kapcsoló:** egy gombbal összehasonlítod a feldolgozott és az érintetlen hangot.
- **Lejátszási lista** fájlokból és mappákból, behúzással is. A lista és a beállítások megmaradnak kilépés után.

Formátumok: MP3, FLAC, OGG Vorbis, WAV, M4A/AAC, AIFF.

## Billentyűk

| Billentyű | Mit csinál |
| --- | --- |
| Szóköz | Lejátszás, szünet |
| ← → | Tekerés 5 másodperccel |
| ↑ ↓ | Hangerő |
| N, P | Következő, előző |
| B | Eredeti hang be, ki |

## Fordítás forrásból

```sh
cargo run --release
```

Linuxon az ALSA fejlesztői csomagja kell hozzá (`libasound2-dev`, Archon `alsa-lib`).

## In English

Zengő ("resounding") is a music player for Linux and Windows with a 10-band equalizer you drag directly on the live spectrum, a limiter, stereo width control and VU meters. The interface is in Hungarian. Installers are on the [releases page](https://github.com/Botirocky/zengo/releases/latest).

## Licenc

MIT. A Barlow és a JetBrains Mono betűtípus az [SIL Open Font License](assets/fonts/OFL.txt) alatt használható.
