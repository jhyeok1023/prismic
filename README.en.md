# prismic

[한국어](README.md) | [English](README.en.md) | [日本語](README.ja.md) | [简体中文](README.zh-Hans.md)

A BMS player.

## Features

- Platforms: Linux
- Chart formats: `.bms`, `.bme`, `.bml` (7K SP)
- Automatic text encoding detection: Shift_JIS, EUC-KR (CP949), UTF-8
- `#RANDOM`/`#IF`, long notes (`#LNTYPE 1`, `#LNOBJ`), mine notes
- BGA images and videos
- Judgment, gauge (NORMAL) and scoring modeled on beatmania IIDX
- Hi-speed, SUD+, LIFT, judgment and display offsets, autoplay
- LR2 skins (song select, decide, play, result)
- Song select: folders, option panel, song preview
- Play records
- Low-latency audio output (PipeWire)
- Settings launcher: key config, skin selection, launcher language (Korean, English, Japanese, Simplified Chinese)

## Installation

Download the Linux (`.tar.gz`) archive from [Releases](https://github.com/jhyeok1023/prismic/releases) and extract it.
The Linux archive requires the SDL3, PipeWire, and FFmpeg runtime libraries to be installed on the system.

## Usage

1. Put skins in the `Skins` folder next to the executable.
2. Run `prismic-launcher` to set your song folders, key config, and skins.
3. Run `prismic`. It starts at the song select screen.

The settings (`config.toml`) and play records (`records.db`) are stored next to the executable.

### Reporting problems

Attach `Logs/prismic_rCURRENT.log` from next to the executable. For more detail, run with the environment variable `RUST_LOG=debug`.

## Building from source

You need a recent stable [Rust](https://rustup.rs/) toolchain (edition 2024) and the dependencies below.

### Linux

Install SDL3, the PipeWire development headers, the FFmpeg development files, and libclang (for generating bindings).

| Distribution | Command |
|---|---|
| Fedora | `sudo dnf install SDL3-devel pipewire-devel clang-devel ffmpeg-devel` (`ffmpeg-devel` is from RPM Fusion) |
| Debian/Ubuntu | `sudo apt install libsdl3-dev libpipewire-0.3-dev libclang-dev libavcodec-dev libavformat-dev libavutil-dev libswscale-dev libswresample-dev` |
| Arch | `sudo pacman -S sdl3 pipewire clang ffmpeg` |

```sh
cargo run --release                       # game
cargo run --release -p prismic-launcher   # settings launcher
```

### Development checks

```sh
cargo test --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
```

## AI usage

This project is developed with extensive AI assistance.
Most of the code is written with Claude Code, under my direction and review.

## License

This project is licensed under the [BSD-3-Clause](LICENSE) license.
