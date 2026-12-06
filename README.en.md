# prismic

[한국어](README.md) | [English](README.en.md) | [日本語](README.ja.md) | [简体中文](README.zh-Hans.md)

A BMS player.

## Features

- Platforms: Linux, Windows
  - The Windows build has only been cross-compiled on Linux. Audio, input, and latency have not yet been tested on real Windows.
- Chart formats: `.bms`, `.bme`, `.bml` (7K SP)
- Automatic text encoding detection: Shift_JIS, EUC-KR (CP949), UTF-8
- `#RANDOM`/`#IF`, long notes (`#LNTYPE 1`, `#LNOBJ`), mine notes
- BGA images and videos (FFmpeg)
- Judgment, gauge (NORMAL) and scoring modeled on beatmania IIDX
- Hi-speed, SUD+, LIFT, judgment and display offsets, autoplay
- LR2 skins (play, song select, decide, result)
- Song select: folders, option panel, song preview
- Result screen and play records (SQLite)
- Low-latency audio output (PipeWire on Linux, WASAPI on Windows) with a custom keysound mixer
- Launcher (`prismic-launcher`): settings, key config, skin selection, launcher language (Korean, English, Japanese, Simplified Chinese)

## Building locally

You need the [Rust](https://rustup.rs/) toolchain (a recent stable release that supports edition 2024) and the dependencies below.

### Linux

You need SDL3 (found via `pkg-config`), the PipeWire development headers, the FFmpeg development files, and libclang.
The PipeWire and FFmpeg bindings are generated with libclang at build time.

- Fedora: `sudo dnf install SDL3-devel pipewire-devel clang-devel ffmpeg-devel` (`ffmpeg-devel` is from RPM Fusion)
- Debian/Ubuntu: `sudo apt install libsdl3-dev libpipewire-0.3-dev libclang-dev libavcodec-dev libavformat-dev libavutil-dev libswscale-dev libswresample-dev`
- Arch: `sudo pacman -S sdl3 pipewire clang ffmpeg`

### Windows

- Download an FFmpeg **LGPL shared** build (it ships `include/`, `lib/` and `bin/`), set `FFMPEG_DIR` to its root, and install LLVM (for libclang).
- After building, copy the `avcodec`, `avformat`, `avutil`, `swscale` and `swresample` DLLs from `bin/` next to `prismic.exe`.
- To cross-compile from Linux, see `scripts/build-windows.sh` and [docs/adr/0022-windows-wasapi-and-raw-input.md](docs/adr/0022-windows-wasapi-and-raw-input.md).

### Build and run

```sh
cargo build --release
cargo run --release                          # starts at the song select screen
cargo run --release -p prismic-launcher      # settings launcher
```

The settings (`config.toml`) and play records (`records.db`) are stored next to the executable, and skins go in the `Skins` folder next to it.
Set your song folders in the launcher.

If something goes wrong, attach `prismic_rCURRENT.log` from the `Logs` folder next to the executable when you report it. For more detail, run with the environment variable `RUST_LOG=debug`.

During development, check your changes with:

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
