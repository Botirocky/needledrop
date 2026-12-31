# Needledrop

A music player for Linux and Windows, written in Rust. Your collection sits on the left, your playlists on the right, and a ten-band equalizer is one key away. A two-deck mixer is built in, and it can take a song apart into vocals, drums, bass, guitar, piano and the rest.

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
- Album covers on one wall, sorted by artist, title, year or date added
- Ctrl+K finds any track, playlist or command
- Several playlists in tabs: sort, filter, drag to reorder, undo, import and export M3U
- Star ratings, play counts, and smart playlists: top rated, most played, recently played, recently added, never played, or your own rules for genre, year, tempo and rating
- Tempo and key columns, and a list of tracks that mix well with the one you picked
- Group the collection by artist, genre, year or folder
- Put a playlist in mixing order, by tempo and key
- Copy the files of a playlist to a folder, such as a USB stick
- Tag editor for one track or many, and removal of duplicates and missing files
- Missing covers can be looked up online with one click
- Listening statistics: the last two weeks, top artists and top tracks
- Shuffle without repeats, repeat, a queue you can see and reorder, and the last session restored on start

**Playback**

- Gapless, or a crossfade of 2 to 20 seconds
- ReplayGain, with measured loudness for files that have no tags, and a limiter that keeps boosted bands from distorting
- Waveform seek bar, cover art, and lyrics that follow the song when timed lyrics are available. Missing lyrics can be looked up on [LRCLIB](https://lrclib.net) with one click
- Clickable track lists for long recordings that come with a .cue file
- Bleep explicit words, in English and Hungarian, with a beep, buzzer, scratch or silence. Press X to turn it on or off. It needs timed lyrics, and works out where a word sits from the start of its line, so for full safety you can cover whole lines. Split tracks lose only the vocals under the bleep, other tracks get quieter too
- Skip silence at the start and end of tracks
- Keep the music going: when the playlist ends, similar tracks from your collection follow
- Sound effects: headphone crossfeed, orbit, tape warmth, vinyl crackle and rain
- Speed from 0.5 to 2 times with the pitch kept, and repeating a part you mark
- Tracks over 20 minutes carry on where you left them
- Full-screen view with cover, lyrics and analyzer, and a mini player
- Sleep timer that fades out, or stop after the current track
- Alarm that starts the music at a set time, while Needledrop is open and the computer is awake
- Choice of output device
- Media keys and desktop player controls on Linux (MPRIS)

![Album covers on one wall](docs/albums.png)

![Full-screen view with cover, lyrics and analyzer](docs/fullscreen.png)

**Phone remote**

<img src="docs/phone.png" width="260" alt="Phone page with cover, controls and the next tracks">

- Turn it on in Settings, Phone, and scan the QR code. There is no app to install
- Play, skip, seek, volume, search your collection and add to the queue
- Your phone must be on the same network as the computer. If Windows asks, allow Needledrop on private networks
- The address holds a secret key, and one click replaces it. The connection is plain http, so use it on a network you trust
- It is off until you turn it on

**YouTube**

- Paste the address of a video or a whole playlist under Online, YouTube, or search by title and artist
- A track starts after a few seconds, and the next one is fetched while you listen
- YouTube tracks behave like any other: equalizer, lyrics, tempo and key, both decks and stems
- The newest 2 GB of played tracks stay in a cache, so they start at once next time
- It uses [yt-dlp](https://github.com/yt-dlp/yt-dlp). If you do not have it, one click downloads it from its GitHub page, and the same button updates it when YouTube changes something
- Live streams cannot be played. Check that what you play is fine under YouTube's terms and the law where you live

**Radio and podcasts**

![Online tab with a radio station playing](docs/radio.png)

- Search thousands of stations by name, genre or country, or play any MP3, AAC, OGG or FLAC stream address
- Keep the ones you like. The song name shows up when the station sends it
- Record what you hear
- Search podcasts or paste a feed address, and keep your favorites. Episodes are downloaded, so they play offline and carry on where you left them if they are over 20 minutes

**Equalizer and analyzer**

- Ten bands from 60 Hz to 16 kHz, −24 to +12 dB, with preamp and stereo balance
- 18 presets, plus your own
- Seven analyzers: blocks, bars, turbine, level meter, oscilloscope, spectrogram and stereo field

**Stems**

![The vocals of one deck over the music of the other](docs/stems.png)

- Split any track into vocals, drums, bass, guitar, piano and other, then mute, solo or set the level of each one while it plays
- One click for acapella, instrumental or only drums and bass
- Vocals of one deck over the music of the other, in time
- Send only one part through the effect, echo and reverb
- Save the stems and an instrumental as FLAC, or split a whole playlist ahead of time
- Splitting starts where you are listening and runs on your own computer. On a fast one it takes about half the playing time and 1 GB of memory. Finished tracks are kept, up to 6 GB
- The first use downloads about 155 MB: the [HT-Demucs](https://github.com/facebookresearch/demucs) model from Hugging Face and [ONNX Runtime](https://onnxruntime.ai) from PyPI
- Works on 64-bit Intel and AMD computers, with tracks up to 15 minutes

**Drum machine and synth**

![The drum machine running in time with a deck](docs/drums.png)

- Six drums and 16 steps, with four sets of sounds, nine ready-made patterns and swing
- The drums follow the tempo and beat of the playing deck. When nothing plays, they keep their own tempo
- A synth whose 16 pads hold only the notes of the track's key, so they fit the music. You can also pick the key yourself
- Bass, pluck, organ, strings, lead and bells, with tone and an echo on the beat
- Chords from one pad, held notes, and an arpeggio in time with the track
- Play the pads with the mouse, the computer keyboard or a MIDI controller

![The synth holding a chord](docs/synth.png)

**Mixer**

![Two decks playing in the mixer](docs/mixer.png)

- Platters you can scratch, nudge, reverse, brake and spin back, with slip mode
- Sync that locks tempo and beats, with scrolling waveforms on a beat grid
- Key detection, key lock and key shift by semitones
- Eight pads per deck for hot cues, loops from ¼ to 32 beats, loop rolls, beat jumps, and loops you set and resize by hand. Hot cues are remembered for each track, and Auto sets them where the music changes
- Channel strips with three-band EQ and kill buttons, filter, echo, reverb, pan and fader
- Beat-synced flanger, phaser, gate, crusher, tremolo, wah, robot voice, stutter, drive, riser and pump
- Vocal cut for stereo recordings
- Slice pads that repeat one of the current eight beats while held, and pads that play a cue point in other keys
- Touch pads: filter sideways, echo up, reverb down
- The same track on both decks with one key, and a key button that fits the other deck
- Eight-pad sampler with built-in sounds, your own files, or beats grabbed from a deck, and talkover
- Headphone cueing on a second sound card, or through a DJ splitter cable
- MIDI controllers: press Learn in Settings, then move the knob you want to use. Knobs take over softly, so nothing jumps
- Mixes that line up tempo and beats by themselves, in eight styles: fade, bass swap, filter, echo out, cut, stem swap, loop roll and spinback
- Automatic gain
- Crossfader with smooth and sharp curves, automatic mixing, VU meters, compressor, stereo width
- Recording to FLAC or WAV, with a cue sheet of the tracks you played

Tracks longer than 25 minutes play in the mixer, but cannot be scratched or reversed.

Formats: MP3, FLAC, OGG Vorbis, WAV, M4A/AAC, AIFF.

Radio does not support HLS (`.m3u8`) streams.

Needledrop goes online only when you ask it to:

- Find lyrics online sends the title, artist, album and length of that track to lrclib.net. Look up missing lyrics, off by default, does the same for every track without timed lyrics while the bleep is on
- Find cover online sends the artist, album and title to the iTunes catalogue
- YouTube search sends your search words to YouTube, and playing a track or a playlist connects to YouTube
- Getting stem separation connects to huggingface.co and pypi.org. Your music is never uploaded
- Getting the YouTube helper connects to github.com
- Station search sends your search words to radio-browser.info, and playing a station connects to that station
- Podcast search sends your search words to the Apple Podcasts directory. Opening a podcast or an episode connects to the server that hosts it

## Keyboard

| Key | Action |
| --- | --- |
| Space | Play, pause |
| N, P | Next, previous track |
| ← → | Seek 5 seconds |
| Ctrl+↑ ↓ | Volume |
| Ctrl+K | Find a track, playlist or command |
| Ctrl+G | Album covers |
| E | Equalizer |
| R | Sound effects |
| F11 | Full-screen view |
| Ctrl+M | Mini player |
| , . | Slower, faster |
| A | Repeat a part: start, end, off |
| B | Original sound on, off |
| X | Bleep explicit words on, off |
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
| G | Drum machine on, off |
| T | Talkover on, off |
| K | Key lock on, off |
| V | Vocals on, off |
| Ctrl+1 to 6 | Vocals, drums, bass, guitar, piano, other on, off |
| D | The same track on the other deck |
| , . | Hold to nudge back, forward |

## Build from source

```sh
cargo run --release
```

On Linux you need the ALSA development package (`libasound2-dev`, or `alsa-lib` on Arch).

## License

MIT. The Barlow and JetBrains Mono fonts are used under the [SIL Open Font License](assets/fonts/OFL.txt).
