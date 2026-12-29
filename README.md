# Needledrop

A music player for Linux and Windows, written in Rust. Your collection sits on the left, your playlists on the right, and a ten-band equalizer is one key away. A two-deck mixer is built in for when you want to blend tracks yourself.

![Needledrop player with lyrics, ratings, tempo and key](docs/needledrop.png)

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

**Collection and playlists**

- Folders are scanned into an artist, album and track tree with covers and search
- Several playlists in tabs: sort, filter, drag to reorder, undo, import and export M3U
- Star ratings, play counts, and smart playlists: top rated, most played, recently played, recently added, never played
- Tempo and key columns, and a list of tracks that mix well with the one you picked
- Group the collection by artist, genre, year or folder
- Tag editor for one track or many, and duplicate removal
- Shuffle without repeats, repeat, play queue, and the last session restored on start

**Playback**

- Gapless, or a crossfade of 2 to 20 seconds
- ReplayGain, and a limiter that keeps boosted bands from distorting
- Waveform seek bar, cover art, and lyrics that follow the song when timed lyrics are available. Missing lyrics can be looked up on [LRCLIB](https://lrclib.net) with one click
- Full-screen view with cover, lyrics and analyzer
- Sleep timer that fades out, or stop after the current track
- Choice of output device
- Media keys and desktop player controls on Linux (MPRIS)

![Full-screen view with cover, lyrics and analyzer](docs/fullscreen.png)

**Equalizer and analyzer**

- Ten bands from 60 Hz to 16 kHz, −24 to +12 dB, with preamp and stereo balance
- 18 presets, plus your own
- Four analyzers: blocks, bars, turbine and level meter

**Mixer**

![Two decks playing in the mixer](docs/mixer.png)

- Platters you can scratch, nudge, reverse, brake and spin back, with slip mode
- Sync that locks tempo and beats, with scrolling waveforms on a beat grid
- Key detection, key lock and key shift by semitones
- Eight pads per deck for hot cues, loops from ¼ to 32 beats, loop rolls, beat jumps, and loops you set and resize by hand. Hot cues are remembered for each track
- Channel strips with three-band EQ and kill buttons, filter, echo, reverb, pan and fader
- Beat-synced flanger, phaser, gate, crusher, tremolo, wah and robot voice
- Vocal cut for stereo recordings
- Eight-pad sampler with built-in sounds or your own files, and talkover
- Headphone cueing on a second sound card, or through a DJ splitter cable
- MIDI controllers: press Learn in Settings, then move the knob you want to use
- Mixes that line up tempo and beats by themselves, and automatic gain
- Crossfader with smooth and sharp curves, automatic mixing, VU meters, compressor, stereo width, and recording to WAV

Tracks longer than 25 minutes play in the mixer, but cannot be scratched or reversed.

Formats: MP3, FLAC, OGG Vorbis, WAV, M4A/AAC, AIFF.

Needledrop goes online only when you click Find lyrics online. It then sends the title, artist, album and length of that track to lrclib.net.

## Keyboard

| Key | Action |
| --- | --- |
| Space | Play, pause |
| N, P | Next, previous track |
| ← → | Seek 5 seconds |
| Ctrl+↑ ↓ | Volume |
| E | Equalizer |
| F11 | Full-screen view |
| B | Original sound on, off |
| Ctrl+F | Search the playlist |
| Enter, Delete | Play, remove the selected tracks |
| Ctrl+J | Jump to the current track |
| Ctrl+Z | Undo a playlist change |

In the mixer:

| Key | Action |
| --- | --- |
| ↑ ↓ | Volume |
| M | Mix into the next track now |
| 1 to 8 | Set a hot cue, or jump to it |
| C | Cue: set, hold to listen, or go back |
| S | Sync to the other deck |
| L | Loop on, off |
| I, O | Loop in, loop out |
| F1 to F8 | Play a sample |
| T | Talkover on, off |
| K | Key lock on, off |
| , . | Hold to nudge back, forward |

## Build from source

```sh
cargo run --release
```

On Linux you need the ALSA development package (`libasound2-dev`, or `alsa-lib` on Arch).

## License

MIT. The Barlow and JetBrains Mono fonts are used under the [SIL Open Font License](assets/fonts/OFL.txt).
