# Needledrop

A two-deck music player and mixing console for Linux and Windows, written in Rust. Blend tracks with a crossfader, work each channel with knobs and effects, and shape the master by dragging the equalizer curve on the live spectrum.

![Needledrop main window](docs/needledrop.png)

## Install

**Windows:** download and run [needledrop-setup-windows-x86_64.exe](https://github.com/Botirocky/needledrop/releases/latest/download/needledrop-setup-windows-x86_64.exe). No admin rights needed. The installer is not code signed, so SmartScreen may ask first: choose More info, then Run anyway.

**Any Linux distro:**

```sh
curl -fsSL https://github.com/Botirocky/needledrop/releases/latest/download/install.sh | sh
```

It installs into `~/.local` without root. To uninstall:

```sh
curl -fsSL https://github.com/Botirocky/needledrop/releases/latest/download/install.sh | sh -s -- --uninstall
```

**Debian, Ubuntu, Mint:** get [needledrop-linux-amd64.deb](https://github.com/Botirocky/needledrop/releases/latest/download/needledrop-linux-amd64.deb), then run `sudo apt install ./needledrop-linux-amd64.deb`

## Features

**Decks**

- Two decks with waveforms, tempo detection, ±25% tempo control and tempo matching
- Three cue points and seamless loops from ½ to 16 beats on each deck

**Console**

- Channel strips with trim, three-band EQ, sweep filter, echo, reverb, pan, mute, fader and level meter
- Crossfader, plus Auto mix: the next track blends in before the current one ends
- Record the mix to a WAV file

**Master**

- 10-band EQ, ±12 dB per band, with eight presets. Drag or scroll a point, double-click to reset it
- Preamp, glue compressor, stereo width and a limiter that keeps boosted bands from distorting
- Original sound switch to compare with all master processing off
- Live spectrum and VU meters

Knobs: drag up or down, scroll, or double-click to reset.

Formats: MP3, FLAC, OGG Vorbis, WAV, M4A/AAC, AIFF.

## Keyboard

| Key | Action |
| --- | --- |
| Space | Play, pause the active deck |
| ← → | Seek 5 seconds |
| ↑ ↓ | Volume |
| N, P | Next, previous track |
| M | Mix into the next track now |
| 1, 2, 3 | Set a cue point, or jump to it |
| L | Loop on, off |
| B | Original sound on, off |

## Build from source

```sh
cargo run --release
```

On Linux you need the ALSA development package (`libasound2-dev`, or `alsa-lib` on Arch).

## License

MIT. The Barlow and JetBrains Mono fonts are used under the [SIL Open Font License](assets/fonts/OFL.txt).
