# prismic

Unity BMS player

## Build requirements

Linux audio output talks to PipeWire directly. `pipewire-sys` generates bindings at build time,
so it needs the PipeWire development headers and libclang:

- Fedora: `sudo dnf install pipewire-devel clang-devel`
- Debian/Ubuntu: `sudo apt install libpipewire-0.3-dev libclang-dev`
- Arch: `sudo pacman -S pipewire clang`

BGA videos are decoded with FFmpeg through `ffmpeg-next`, which also generates bindings with libclang:

- Fedora: `sudo dnf install ffmpeg-devel` (from RPM Fusion)
- Debian/Ubuntu: `sudo apt install libavcodec-dev libavformat-dev libavutil-dev libswscale-dev libswresample-dev`
- Arch: `sudo pacman -S ffmpeg`
- Windows: download an FFmpeg **LGPL shared** build that ships `include/`, `lib/` and `bin/`,
  set `FFMPEG_DIR` to its root and install LLVM (for libclang).
  Copy the `avcodec`, `avformat`, `avutil`, `swscale` and `swresample` DLLs from `bin/` next to `prismic.exe`.

## Checking audio latency

While a chart is playing, run `pw-top` and look at the `prismic` node.
`QUANT` is the actual cycle length in frames (requested: 128) and `RATE` should be 48000.

## AI Usage

This project is developed with extensive AI assistance.
Most of the code is written with Claude Code, under my direction and review.

## License

This project is licensed under the [BSD-3-Clause](LICENSE).
